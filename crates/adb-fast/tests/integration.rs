use std::fs::File;
use std::io::Write;
use std::sync::Arc;

use adb_fast::{
    AdbClient, AdbClientConfig, AdbMessageHeader, AdbPacket, PackageFormat, ScreenCapture,
    ScreenCaptureFormat, TcpAdbClient, ZipSafetyLimits, adb_cmd, compute_file_sha256,
    extract_package_bundle, find_nodes, inspect_package_bundle, parse_adb_devices_output,
    parse_bounds, parse_uiautomator_xml, read_adb_packet, write_adb_packet,
};
use tempfile::TempDir;
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use vmm_core::error::AegisErrorCode;
use zip::CompressionMethod;
use zip::write::{SimpleFileOptions, ZipWriter};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn synthetic_png(width: u32, height: u32) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]);
    out.extend_from_slice(&13u32.to_be_bytes());
    out.extend_from_slice(b"IHDR");
    out.extend_from_slice(&width.to_be_bytes());
    out.extend_from_slice(&height.to_be_bytes());
    out.extend_from_slice(&[8, 6, 0, 0, 0]);
    out.extend_from_slice(&0u32.to_be_bytes());
    out
}

#[derive(Default)]
struct MockAdbState {
    pushed_files: Vec<(String, u32, u32, Vec<u8>)>,
    shell_commands: Vec<String>,
}

async fn spawn_mock_adb_server(
    require_auth: bool,
    fail_sync_msg: Option<String>,
    stall_on_open: bool,
    png_bytes: Vec<u8>,
) -> TestResult<(String, Arc<Mutex<MockAdbState>>)> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?.to_string();
    let state = Arc::new(Mutex::new(MockAdbState::default()));
    let state_clone = Arc::clone(&state);

    tokio::spawn(async move {
        let Ok((mut stream, _)) = listener.accept().await else {
            return;
        };
        let Ok(cnxn) = read_adb_packet(&mut stream, 1024 * 1024).await else {
            return;
        };
        if cnxn.header.command != adb_cmd::A_CNXN {
            return;
        }
        if require_auth {
            let auth = AdbPacket::new(adb_cmd::A_AUTH, adb_cmd::AUTH_TOKEN, 0, vec![0xAB; 20]);
            let _ = write_adb_packet(&mut stream, &auth).await;
            return;
        }
        let banner = b"device::ro.product.model=AegisLoopback\0".to_vec();
        let reply = AdbPacket::new(adb_cmd::A_CNXN, adb_cmd::A_VERSION, 65_536, banner);
        if write_adb_packet(&mut stream, &reply).await.is_err() {
            return;
        }

        let mut remote_counter = 100u32;
        loop {
            let Ok(open) = read_adb_packet(&mut stream, 1024 * 1024).await else {
                break;
            };
            if open.header.command == adb_cmd::A_CLSE {
                continue;
            }
            if open.header.command != adb_cmd::A_OPEN {
                break;
            }
            if stall_on_open {
                tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                break;
            }
            let local_id = open.header.arg0;
            let remote_id = remote_counter;
            remote_counter += 1;
            let dest = String::from_utf8_lossy(&open.payload)
                .trim_end_matches('\0')
                .to_owned();

            let okay = AdbPacket::new(adb_cmd::A_OKAY, remote_id, local_id, Vec::new());
            if write_adb_packet(&mut stream, &okay).await.is_err() {
                break;
            }

            if let Some(cmd) = dest.strip_prefix("shell:") {
                state_clone.lock().await.shell_commands.push(cmd.to_owned());
                let response = if cmd == "getprop ro.build.version.sdk" {
                    b"36\n".to_vec()
                } else if cmd.starts_with("pm install-create") {
                    b"Success: created install session [4242]\n".to_vec()
                } else if cmd.starts_with("pm install-write") {
                    b"Success: streamed bytes\n".to_vec()
                } else if cmd.starts_with("pm install-commit") {
                    b"Success\n".to_vec()
                } else {
                    format!("echo:{cmd}").into_bytes()
                };
                let mid = response.len() / 2;
                for chunk in [&response[..mid], &response[mid..]] {
                    if chunk.is_empty() {
                        continue;
                    }
                    let wrte = AdbPacket::new(adb_cmd::A_WRTE, remote_id, local_id, chunk.to_vec());
                    let _ = write_adb_packet(&mut stream, &wrte).await;
                    let _ = read_adb_packet(&mut stream, 1024 * 1024).await;
                }
                let clse = AdbPacket::new(adb_cmd::A_CLSE, remote_id, local_id, Vec::new());
                let _ = write_adb_packet(&mut stream, &clse).await;
                let _ = read_adb_packet(&mut stream, 1024 * 1024).await;
            } else if dest == "exec:screencap -p" {
                let wrte = AdbPacket::new(adb_cmd::A_WRTE, remote_id, local_id, png_bytes.clone());
                let _ = write_adb_packet(&mut stream, &wrte).await;
                let _ = read_adb_packet(&mut stream, 1024 * 1024).await;
                let clse = AdbPacket::new(adb_cmd::A_CLSE, remote_id, local_id, Vec::new());
                let _ = write_adb_packet(&mut stream, &clse).await;
                let _ = read_adb_packet(&mut stream, 1024 * 1024).await;
            } else if dest == "sync:" {
                let mut cur_path = String::new();
                let mut cur_mode = 0u32;
                let mut cur_data = Vec::new();
                loop {
                    let Ok(pkt) = read_adb_packet(&mut stream, 1024 * 1024).await else {
                        break;
                    };
                    if pkt.header.command == adb_cmd::A_CLSE {
                        break;
                    }
                    if pkt.header.command != adb_cmd::A_WRTE {
                        continue;
                    }
                    let ack = AdbPacket::new(adb_cmd::A_OKAY, remote_id, local_id, Vec::new());
                    let _ = write_adb_packet(&mut stream, &ack).await;

                    if pkt.payload.len() < 8 {
                        continue;
                    }
                    let tag: [u8; 4] = [
                        pkt.payload[0],
                        pkt.payload[1],
                        pkt.payload[2],
                        pkt.payload[3],
                    ];
                    let arg = u32::from_le_bytes([
                        pkt.payload[4],
                        pkt.payload[5],
                        pkt.payload[6],
                        pkt.payload[7],
                    ]);
                    if tag == adb_cmd::SYNC_SEND {
                        let spec = String::from_utf8_lossy(&pkt.payload[8..8 + arg as usize]);
                        if let Some((p, m)) = spec.rsplit_once(',') {
                            cur_path = p.to_owned();
                            cur_mode = m.parse().unwrap_or(0o644);
                        }
                    } else if tag == adb_cmd::SYNC_DATA {
                        cur_data.extend_from_slice(&pkt.payload[8..8 + arg as usize]);
                    } else if tag == adb_cmd::SYNC_DONE {
                        state_clone.lock().await.pushed_files.push((
                            cur_path.clone(),
                            cur_mode,
                            arg,
                            cur_data.clone(),
                        ));
                        let resp = if let Some(ref msg) = fail_sync_msg {
                            let mut buf = Vec::new();
                            buf.extend_from_slice(&adb_cmd::SYNC_FAIL);
                            buf.extend_from_slice(&(msg.len() as u32).to_le_bytes());
                            buf.extend_from_slice(msg.as_bytes());
                            buf
                        } else {
                            let mut buf = Vec::new();
                            buf.extend_from_slice(&adb_cmd::SYNC_OKAY);
                            buf.extend_from_slice(&0u32.to_le_bytes());
                            buf
                        };
                        let wrte = AdbPacket::new(adb_cmd::A_WRTE, remote_id, local_id, resp);
                        let _ = write_adb_packet(&mut stream, &wrte).await;
                        let _ = read_adb_packet(&mut stream, 1024 * 1024).await;
                    } else if tag == adb_cmd::SYNC_QUIT {
                        break;
                    }
                }
            }
        }
    });

    Ok((addr, state))
}

#[tokio::test]
async fn tcp_adb_client_roundtrip_shell_sync_screencap_and_install() -> TestResult {
    let png = synthetic_png(1920, 1080);
    let (addr, state) = spawn_mock_adb_server(false, None, false, png.clone()).await?;

    let mut client = TcpAdbClient::new(addr.clone(), AdbClientConfig::default());
    let banner = client.connect().await?;
    assert!(banner.contains("AegisLoopback"));

    let devices = client.list_devices().await?;
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].state, "device");

    let sdk = client.shell_exec("getprop ro.build.version.sdk").await?;
    assert_eq!(sdk.trim(), "36");

    let payload: Vec<u8> = (0..70_000).map(|i| (i % 251) as u8).collect();
    client
        .push_file("/data/local/tmp/blob.bin", &payload, 0o644, 1_700_000_000)
        .await?;
    {
        let guard = state.lock().await;
        assert_eq!(guard.pushed_files.len(), 1);
        assert_eq!(guard.pushed_files[0].0, "/data/local/tmp/blob.bin");
        assert_eq!(guard.pushed_files[0].1, 0o644);
        assert_eq!(guard.pushed_files[0].2, 1_700_000_000);
        assert_eq!(guard.pushed_files[0].3, payload);
    }

    let shot = client.screencap_png().await?;
    assert_eq!(shot.width, 1920);
    assert_eq!(shot.height, 1080);
    assert_eq!(shot.format, ScreenCaptureFormat::Png);
    assert_eq!(shot.bytes, png);

    let dir = TempDir::new()?;
    let apk_path = dir.path().join("demo.apk");
    write_synthetic_apk(&apk_path)?;
    let plan = inspect_package_bundle(&apk_path, &ZipSafetyLimits::default())?;
    let commit = client.install_staged_plan(&plan).await?;
    assert!(commit.contains("Success"));

    client.disconnect().await?;
    assert!(client.list_devices().await?.is_empty());
    Ok(())
}

#[tokio::test]
async fn tcp_adb_client_handles_auth_sync_fail_and_timeout() -> TestResult {
    let (auth_addr, _) = spawn_mock_adb_server(true, None, false, synthetic_png(1, 1)).await?;
    let mut auth_client = TcpAdbClient::new(auth_addr, AdbClientConfig::default());
    let Err(auth_err) = auth_client.connect().await else {
        return Err("expected AUTH rejection".into());
    };
    assert!(auth_err.message.contains("AUTH"));

    let (fail_addr, _) = spawn_mock_adb_server(
        false,
        Some("read-only filesystem".to_owned()),
        false,
        synthetic_png(1, 1),
    )
    .await?;
    let mut fail_client = TcpAdbClient::new(fail_addr, AdbClientConfig::default());
    fail_client.connect().await?;
    let Err(sync_err) = fail_client.push_file("/system/x", b"hi", 0o644, 0).await else {
        return Err("expected SYNC FAIL error".into());
    };
    assert!(sync_err.message.contains("read-only filesystem"));

    let (slow_addr, _) = spawn_mock_adb_server(false, None, true, synthetic_png(1, 1)).await?;
    let mut slow_client = TcpAdbClient::new(
        slow_addr,
        AdbClientConfig {
            io_timeout_ms: 80,
            ..AdbClientConfig::default()
        },
    );
    slow_client.connect().await?;
    let Err(timeout_err) = slow_client.shell_exec("sleep 5").await else {
        return Err("expected ADB_TIMEOUT".into());
    };
    assert_eq!(timeout_err.code, AegisErrorCode::ADB_TIMEOUT);
    Ok(())
}

#[test]
fn adb_header_rejects_bad_magic_and_checksum() -> TestResult {
    let header = AdbMessageHeader::new(adb_cmd::A_CNXN, 1, 2, b"abc");
    let mut bytes = header.encode();
    bytes[20] ^= 0x01;
    assert!(AdbMessageHeader::decode(&bytes, 1024).is_err());

    let valid = AdbMessageHeader::decode(&header.encode(), 1024)?;
    assert!(valid.verify_payload(b"abd").is_err());

    let devices = parse_adb_devices_output("List of devices attached\n127.0.0.1:5555\tdevice\n");
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].serial, "127.0.0.1:5555");
    Ok(())
}

#[test]
fn uiautomator_malformed_xml_and_bounds_edges() -> TestResult {
    assert!(parse_uiautomator_xml("<hierarchy><node text='unclosed'>").is_err());
    assert!(parse_uiautomator_xml("not xml at all").is_err());
    assert!(parse_bounds("[100,200][50,300]").is_err());
    assert!(parse_bounds("garbage").is_err());

    let xml = r#"<hierarchy>
        <node text="Hello &amp; World" content-desc="Greeting" package="com.a" class="android.widget.TextView" bounds="[0,0][100,50]" />
        <node text="Submit" resource-id="com.a:id/submit" clickable="true" enabled="false" bounds="[10,60][210,120]" />
    </hierarchy>"#;
    let roots = parse_uiautomator_xml(xml)?;
    assert_eq!(find_nodes(&roots, "greeting").len(), 1);
    assert_eq!(
        find_nodes(&roots, "clickable=true && enabled=false").len(),
        1
    );
    assert!(find_nodes(&roots, "   ").is_empty());
    Ok(())
}

fn write_synthetic_apk(path: &std::path::Path) -> TestResult {
    let file = File::create(path)?;
    let mut zip = ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    zip.start_file("AndroidManifest.xml", opts)?;
    zip.write_all(b"synthetic-manifest")?;
    zip.start_file("classes.dex", opts)?;
    zip.write_all(b"dex-bytes")?;
    zip.finish()?;
    Ok(())
}

#[test]
fn sideloader_inspects_apk_xapk_apkm_and_blocks_zip_slip_and_bombs() -> TestResult {
    let dir = TempDir::new()?;

    let apk = dir.path().join("app.apk");
    write_synthetic_apk(&apk)?;
    let (expected_sha, expected_size) = compute_file_sha256(&apk)?;
    let apk_plan = inspect_package_bundle(&apk, &ZipSafetyLimits::default())?;
    assert_eq!(apk_plan.format, PackageFormat::Apk);
    assert_eq!(apk_plan.sha256, expected_sha);
    assert_eq!(apk_plan.size_bytes, expected_size);
    assert_eq!(apk_plan.install_steps.len(), 3);

    let xapk = dir.path().join("game.xapk");
    {
        let f = File::create(&xapk)?;
        let mut z = ZipWriter::new(f);
        let opts = SimpleFileOptions::default();
        z.start_file("manifest.json", opts)?;
        z.write_all(
            br#"{
                "package_name": "com.demo.game",
                "version_name": "1.2.0",
                "version_code": 120,
                "split_apks": [{"file": "base.apk"}, {"file": "config.x86_64.apk"}],
                "expansions": [{"file": "Android/obb/com.demo.game/main.120.obb"}]
            }"#,
        )?;
        z.start_file("base.apk", opts)?;
        z.write_all(b"base-apk")?;
        z.start_file("config.x86_64.apk", opts)?;
        z.write_all(b"abi-apk")?;
        z.start_file("Android/obb/com.demo.game/main.120.obb", opts)?;
        z.write_all(b"obb-data")?;
        z.finish()?;
    }
    let xapk_plan = inspect_package_bundle(&xapk, &ZipSafetyLimits::default())?;
    assert_eq!(xapk_plan.format, PackageFormat::Xapk);
    assert_eq!(xapk_plan.package_name.as_deref(), Some("com.demo.game"));
    assert_eq!(xapk_plan.split_apks.len(), 2);
    assert_eq!(xapk_plan.obb_files.len(), 1);
    let extracted = extract_package_bundle(
        &xapk,
        &dir.path().join("out_xapk"),
        &ZipSafetyLimits::default(),
    )?;
    assert_eq!(extracted.split_paths.len(), 2);
    assert_eq!(extracted.obb_paths.len(), 1);

    let apkm = dir.path().join("suite.apkm");
    {
        let f = File::create(&apkm)?;
        let mut z = ZipWriter::new(f);
        let opts = SimpleFileOptions::default();
        z.start_file("info.json", opts)?;
        z.write_all(br#"{"pname":"com.demo.suite","release_version":"3.0","versioncode":"300"}"#)?;
        z.start_file("base.apk", opts)?;
        z.write_all(b"suite-base")?;
        z.start_file("split_config.en.apk", opts)?;
        z.write_all(b"suite-en")?;
        z.finish()?;
    }
    let apkm_plan = inspect_package_bundle(&apkm, &ZipSafetyLimits::default())?;
    assert_eq!(apkm_plan.format, PackageFormat::Apkm);
    assert_eq!(apkm_plan.package_name.as_deref(), Some("com.demo.suite"));
    assert_eq!(apkm_plan.split_apks.len(), 2);

    for bad_name in [
        "../evil.apk",
        "/etc/passwd",
        "dir\\evil.apk",
        "C:/Windows/evil.apk",
    ] {
        let evil = dir.path().join("evil.apk");
        let f = File::create(&evil)?;
        let mut z = ZipWriter::new(f);
        z.start_file(bad_name, SimpleFileOptions::default())?;
        z.write_all(b"owned")?;
        z.finish()?;
        let Err(err) = inspect_package_bundle(&evil, &ZipSafetyLimits::default()) else {
            return Err(format!("failed to reject {bad_name}").into());
        };
        assert_eq!(err.code, AegisErrorCode::ZIP_SLIP_REJECTED);
    }

    let sym = dir.path().join("sym.apk");
    {
        let f = File::create(&sym)?;
        let mut z = ZipWriter::new(f);
        z.add_symlink(
            "AndroidManifest.xml",
            "/etc/shadow",
            SimpleFileOptions::default(),
        )?;
        z.finish()?;
    }
    let Err(sym_err) = inspect_package_bundle(&sym, &ZipSafetyLimits::default()) else {
        return Err("expected symlink rejection".into());
    };
    assert_eq!(sym_err.code, AegisErrorCode::ZIP_SLIP_REJECTED);

    let bomb = dir.path().join("bomb.apk");
    {
        let f = File::create(&bomb)?;
        let mut z = ZipWriter::new(f);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        z.start_file("AndroidManifest.xml", opts)?;
        z.write_all(b"manifest")?;
        z.start_file("zeros.bin", opts)?;
        z.write_all(&vec![0u8; 200_000])?;
        z.finish()?;
    }
    let Err(bomb_err) = inspect_package_bundle(
        &bomb,
        &ZipSafetyLimits {
            max_entry_uncompressed_bytes: 100_000,
            ..ZipSafetyLimits::default()
        },
    ) else {
        return Err("expected zip bomb rejection".into());
    };
    assert_eq!(bomb_err.code, AegisErrorCode::ZIP_SLIP_REJECTED);
    Ok(())
}

#[test]
fn screencap_validates_png_and_raw_rgba_bgra() -> TestResult {
    let png = synthetic_png(1080, 2400);
    let cap = ScreenCapture::from_png_bytes(png, 1024, "2026-12-23T00:00:00Z")?;
    assert_eq!((cap.width, cap.height), (1080, 2400));

    assert!(ScreenCapture::from_png_bytes(b"not a png".to_vec(), 1024, "t").is_err());
    assert!(ScreenCapture::from_png_bytes(synthetic_png(0, 100), 1024, "t").is_err());
    assert!(ScreenCapture::from_png_bytes(synthetic_png(10, 10), 10, "t").is_err());

    let mut raw = Vec::new();
    raw.extend_from_slice(&1u32.to_le_bytes());
    raw.extend_from_slice(&1u32.to_le_bytes());
    raw.extend_from_slice(&1u32.to_le_bytes());
    raw.extend_from_slice(&0u32.to_le_bytes());
    raw.extend_from_slice(&[10, 20, 30, 255]);
    let raw_cap = ScreenCapture::from_raw_screencap(raw, 1024, "t")?;
    assert_eq!(raw_cap.bytes, vec![30, 20, 10, 255]);
    Ok(())
}
