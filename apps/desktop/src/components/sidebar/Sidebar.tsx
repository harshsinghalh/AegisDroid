import { useCallback, useEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from "react";
import { motion } from "framer-motion";
import {
  Bot,
  Camera,
  FolderKanban,
  Gamepad2,
  Layers,
  Package,
  Play,
  Plus,
  Settings,
  Square,
} from "lucide-react";
import { getLensTransition, stepSpring, type SpringState } from "@/components/liquid-glass";
import { useAegisStore } from "@/store/useAegisStore";
import type { NavSection } from "@/types/ipc";
import {
  SIDEBAR_DRAWER_DEFAULT_WIDTH,
  SIDEBAR_RAIL_WIDTH,
  SIDEBAR_SPRING,
  computeDraggedDrawerWidth,
  computeDrawerContentOpacity,
  resolveSidebarSnapTarget,
} from "./constants";

const NAV_ITEMS: ReadonlyArray<{ id: NavSection; label: string; icon: typeof Layers }> = [
  { id: "instances", label: "Instances", icon: Layers },
  { id: "apps", label: "Apps", icon: Package },
  { id: "keymaps", label: "Keymaps", icon: Gamepad2 },
  { id: "copilot", label: "AI Copilot", icon: Bot },
  { id: "settings", label: "Settings", icon: Settings },
];

/**
 * Kites Motion draggable collapsing sidebar:
 * - Far-left 52px matte-black (#07080B) icon rail with sliding lens active indicator
 * - Adjacent 236px frosted adaptive drawer with live tabular counts and + actions
 * - 1:1 right-seam pointer drag with rubber-banding clamped to [0..280px]
 * - Release < 118px snaps closed; >= 118px snaps open via spring { stiffness: 420, damping: 36, mass: 0.8 }
 * - Collapsed rail right edge drags back open
 */
export function Sidebar() {
  const activeSection = useAegisStore((s) => s.activeSection);
  const setActiveSection = useAegisStore((s) => s.setActiveSection);
  const sidebarFilter = useAegisStore((s) => s.sidebarFilter);
  const setSidebarFilter = useAegisStore((s) => s.setSidebarFilter);
  const instances = useAegisStore((s) => s.instances);
  const selectedInstanceId = useAegisStore((s) => s.selectedInstanceId);
  const selectInstance = useAegisStore((s) => s.selectInstance);
  const createInstance = useAegisStore((s) => s.createInstance);
  const setSidebarOpen = useAegisStore((s) => s.setSidebarOpen);
  const setSidebarWidth = useAegisStore((s) => s.setSidebarWidth);
  const reducedMotion = useAegisStore((s) => s.reducedMotion);
  const glassTier = useAegisStore((s) => s.glassTier);

  const drawerRef = useRef<HTMLDivElement>(null);
  const contentRef = useRef<HTMLDivElement>(null);
  const springRef = useRef<SpringState>({
    value: SIDEBAR_DRAWER_DEFAULT_WIDTH,
    velocity: 0,
    target: SIDEBAR_DRAWER_DEFAULT_WIDTH,
  });
  const rafRef = useRef<number | null>(null);
  const lastMsRef = useRef<number>(0);
  const dragRef = useRef<{ active: boolean; startX: number; startWidth: number }>({
    active: false,
    startX: 0,
    startWidth: SIDEBAR_DRAWER_DEFAULT_WIDTH,
  });

  const [seamHovered, setSeamHovered] = useState(false);
  const [dragging, setDragging] = useState(false);
  const [isCollapsed, setIsCollapsed] = useState(false);

  const applyDrawerDom = useCallback((width: number) => {
    const safeWidth = Math.max(0, width);
    const el = drawerRef.current;
    const contentEl = contentRef.current;
    if (el) {
      el.style.width = `${safeWidth.toFixed(2)}px`;
      el.dataset.drawerWidth = String(Math.round(safeWidth));
    }
    if (contentEl) {
      contentEl.style.opacity = computeDrawerContentOpacity(safeWidth).toFixed(3);
      contentEl.style.pointerEvents = safeWidth < 96 ? "none" : "auto";
    }
  }, []);

  const stopSpring = useCallback(() => {
    if (rafRef.current !== null) {
      cancelAnimationFrame(rafRef.current);
      rafRef.current = null;
    }
  }, []);

  const animateTo = useCallback(
    (target: number) => {
      stopSpring();
      const clampedTarget = Math.max(0, Math.min(SIDEBAR_DRAWER_DEFAULT_WIDTH, target));
      springRef.current.target = clampedTarget;

      if (reducedMotion) {
        springRef.current.value = clampedTarget;
        springRef.current.velocity = 0;
        applyDrawerDom(clampedTarget);
        setIsCollapsed(clampedTarget === 0);
        setSidebarOpen(clampedTarget > 0);
        setSidebarWidth(clampedTarget);
        return;
      }

      lastMsRef.current = performance.now();
      const tick = (now: number) => {
        const dt = Math.min(0.034, Math.max(0.001, (now - lastMsRef.current) / 1000));
        lastMsRef.current = now;
        const { state, settled } = stepSpring(springRef.current, SIDEBAR_SPRING, dt, 0.25);
        springRef.current = state;
        applyDrawerDom(state.value);

        if (settled) {
          rafRef.current = null;
          setIsCollapsed(state.value === 0);
          setSidebarOpen(state.value > 0);
          setSidebarWidth(Math.round(state.value));
          return;
        }
        rafRef.current = requestAnimationFrame(tick);
      };
      rafRef.current = requestAnimationFrame(tick);
    },
    [applyDrawerDom, reducedMotion, setSidebarOpen, setSidebarWidth, stopSpring],
  );

  useEffect(() => {
    applyDrawerDom(SIDEBAR_DRAWER_DEFAULT_WIDTH);
    return stopSpring;
  }, [applyDrawerDom, stopSpring]);

  const handleSeamPointerDown = (ev: ReactPointerEvent<HTMLDivElement>) => {
    ev.preventDefault();
    ev.currentTarget.setPointerCapture(ev.pointerId);
    stopSpring();
    dragRef.current = {
      active: true,
      startX: ev.clientX,
      startWidth: springRef.current.value,
    };
    setDragging(true);
  };

  const handleSeamPointerMove = (ev: ReactPointerEvent<HTMLDivElement>) => {
    if (!dragRef.current.active) return;
    const delta = ev.clientX - dragRef.current.startX;
    const nextWidth = computeDraggedDrawerWidth(dragRef.current.startWidth + delta);
    // Track velocity roughly for smooth spring handoff if interrupted mid-drag.
    springRef.current.velocity = (nextWidth - springRef.current.value) * 60;
    springRef.current.value = nextWidth;
    applyDrawerDom(nextWidth);
    setIsCollapsed(nextWidth < 2);
  };

  const finishDrag = (ev: ReactPointerEvent<HTMLDivElement>) => {
    if (!dragRef.current.active) return;
    if (ev.currentTarget.hasPointerCapture(ev.pointerId)) {
      ev.currentTarget.releasePointerCapture(ev.pointerId);
    }
    dragRef.current.active = false;
    setDragging(false);
    const snapTarget = resolveSidebarSnapTarget(springRef.current.value);
    animateTo(snapTarget);
  };

  const runningCount = instances.filter((i) => i.state === "Running").length;
  const stoppedCount = instances.filter((i) => i.state === "Stopped" || i.state === "Error").length;
  const snapshotCount = instances.filter((i) => i.hasSnapshot).length;

  const groups = Array.from(
    instances.reduce((acc, inst) => {
      acc.set(inst.group, (acc.get(inst.group) ?? 0) + 1);
      return acc;
    }, new Map<string, number>()),
  );

  const filteredInstances = instances.filter((inst) => {
    if (sidebarFilter === "running") return inst.state === "Running";
    if (sidebarFilter === "stopped") return inst.state === "Stopped" || inst.state === "Error";
    if (sidebarFilter === "snapshots") return inst.hasSnapshot;
    return true;
  });

  const lensTransition = getLensTransition(reducedMotion);

  return (
    <aside
      aria-label="Workspace navigation"
      className="relative flex h-full shrink-0 select-none z-40"
      data-testid="aegis-sidebar"
    >
      {/* Far-left 52px matte-black vertical Icon Rail */}
      <nav
        aria-label="Primary sections"
        className="relative flex h-full flex-col items-center py-3 shrink-0"
        style={{
          width: `${SIDEBAR_RAIL_WIDTH}px`,
          backgroundColor: "#07080B",
          borderRight: "1px solid rgba(255,255,255,0.06)",
        }}
      >
        {/* Minimalist geometric brand mark */}
        <button
          type="button"
          onClick={() => animateTo(isCollapsed ? SIDEBAR_DRAWER_DEFAULT_WIDTH : 0)}
          title={isCollapsed ? "Expand sidebar" : "Collapse sidebar"}
          aria-label={isCollapsed ? "Expand sidebar" : "Collapse sidebar"}
          className="mb-5 flex h-8 w-8 items-center justify-center rounded-lg border border-white/10 bg-white/[0.04] text-[#E8EDF5] hover:bg-white/[0.08] transition-colors cursor-pointer"
        >
          <svg width="16" height="16" viewBox="0 0 24 24" fill="none" aria-hidden="true">
            <path
              d="M12 3L20 7.5V16.5L12 21L4 16.5V7.5L12 3Z"
              stroke="currentColor"
              strokeWidth="1.8"
              strokeLinejoin="round"
            />
            <path d="M12 8.5L16 14.5H8L12 8.5Z" fill="#00FF88" />
          </svg>
        </button>

        <div className="flex flex-col items-center gap-2">
          {NAV_ITEMS.map(({ id, label, icon: Icon }) => {
            const active = activeSection === id;
            return (
              <button
                key={id}
                type="button"
                aria-label={label}
                aria-current={active ? "page" : undefined}
                title={label}
                onClick={() => setActiveSection(id)}
                className="relative flex h-9 w-9 items-center justify-center rounded-[10px] transition-colors cursor-pointer"
                style={{
                  color: active ? "#E8EDF5" : "#7F8CA1",
                }}
              >
                {active && (
                  <motion.span
                    layoutId="rail-active-lens"
                    transition={lensTransition}
                    aria-hidden="true"
                    className="absolute inset-0 rounded-[10px]"
                    style={{
                      background: "rgba(255, 255, 255, 0.08)",
                      border: "1px solid rgba(255, 255, 255, 0.14)",
                      boxShadow: "inset 0 1px 0 rgba(255, 255, 255, 0.14)",
                    }}
                  />
                )}
                <Icon size={17} strokeWidth={1.75} className="relative z-[1]" />
              </button>
            );
          })}
        </div>

        {/* Bottom quick expand indicator when drawer is collapsed */}
        <div className="mt-auto">
          <span
            aria-hidden="true"
            className="block h-1.5 w-1.5 rounded-full"
            style={{ backgroundColor: "#00FF88", opacity: 0.7 }}
            title="UI Shell ready (awaiting WHPX)"
          />
        </div>
      </nav>

      {/* Collapsible frosted adaptive drawer */}
      <div
        ref={drawerRef}
        data-testid="sidebar-drawer"
        data-glass-tier={glassTier}
        data-drawer-width={String(SIDEBAR_DRAWER_DEFAULT_WIDTH)}
        className="relative h-full overflow-hidden shrink-0"
        style={{
          width: `${SIDEBAR_DRAWER_DEFAULT_WIDTH}px`,
          backgroundColor: "var(--bg-glass-alpha)",
          backdropFilter: glassTier === "flat" ? "none" : "blur(20px) saturate(160%)",
          WebkitBackdropFilter: glassTier === "flat" ? "none" : "blur(20px) saturate(160%)",
          borderRight: isCollapsed ? "none" : "1px solid var(--border-hairline)",
        }}
      >
        <div
          ref={contentRef}
          className="flex h-full flex-col py-3.5 px-3 aegis-scroll overflow-y-auto overflow-x-hidden"
          style={{ width: `${SIDEBAR_DRAWER_DEFAULT_WIDTH}px` }}
        >
          <div className="mb-3 flex items-center justify-between px-1.5">
            <span className="text-[13px] font-semibold tracking-tight whitespace-nowrap text-[var(--ink-primary)]">
              AegisDroid
            </span>
            <button
              type="button"
              onClick={() => createInstance(`AOSP Node ${instances.length + 1}`)}
              title="New instance"
              aria-label="New instance"
              className="flex h-6 w-6 items-center justify-center rounded-md text-[var(--ink-secondary)] hover:bg-[var(--bg-hover)] hover:text-[var(--ink-primary)] transition-colors cursor-pointer shrink-0"
            >
              <Plus size={14} strokeWidth={2} />
            </button>
          </div>

          {/* Filter status rows */}
          <div className="flex flex-col gap-0.5 mb-3">
            {[
              { id: "all" as const, label: "All", count: instances.length, icon: Layers },
              { id: "running" as const, label: "Running", count: runningCount, icon: Play },
              { id: "stopped" as const, label: "Stopped", count: stoppedCount, icon: Square },
              { id: "snapshots" as const, label: "Snapshots", count: snapshotCount, icon: Camera },
            ].map(({ id, label, count, icon: Icon }) => {
              const active = sidebarFilter === id;
              return (
                <button
                  key={id}
                  type="button"
                  onClick={() => setSidebarFilter(id)}
                  className="flex h-8 w-full items-center justify-between rounded-lg px-2 text-[12.5px] transition-colors cursor-pointer overflow-hidden"
                  style={{
                    backgroundColor: active ? "var(--bg-active)" : "transparent",
                    color: active ? "var(--ink-primary)" : "var(--ink-secondary)",
                    border: active ? "1px solid var(--border-hairline)" : "1px solid transparent",
                  }}
                >
                  <span className="flex items-center gap-2 min-w-0">
                    <Icon size={13.5} strokeWidth={1.75} className="shrink-0 opacity-85" />
                    <span className="whitespace-nowrap overflow-hidden">{label}</span>
                  </span>
                  <span className="font-mono text-[11px] tabular-nums whitespace-nowrap overflow-hidden text-[var(--ink-muted)]">
                    {count}
                  </span>
                </button>
              );
            })}
          </div>

          <div className="my-2 h-px w-full bg-[var(--border-hairline)]" />

          {/* Groups section */}
          <div className="mb-3">
            <div className="mb-1 flex items-center justify-between px-2">
              <span className="text-[10.5px] font-medium uppercase tracking-wider text-[var(--ink-muted)] whitespace-nowrap overflow-hidden">
                Groups
              </span>
              <button
                type="button"
                onClick={() => createInstance(`Lab ${instances.length + 1}`, "Custom")}
                className="text-[var(--ink-muted)] hover:text-[var(--ink-primary)] cursor-pointer"
                aria-label="Add group instance"
              >
                <Plus size={12} />
              </button>
            </div>
            <div className="flex flex-col gap-0.5">
              {groups.map(([groupName, count]) => (
                <div
                  key={groupName}
                  className="flex h-7 items-center justify-between rounded-md px-2 text-[12px] text-[var(--ink-secondary)] overflow-hidden"
                >
                  <span className="flex items-center gap-2 min-w-0">
                    <FolderKanban size={13} className="shrink-0 opacity-70" />
                    <span className="whitespace-nowrap overflow-hidden">{groupName}</span>
                  </span>
                  <span className="font-mono text-[11px] tabular-nums whitespace-nowrap overflow-hidden text-[var(--ink-muted)]">
                    {count}
                  </span>
                </div>
              ))}
            </div>
          </div>

          <div className="my-2 h-px w-full bg-[var(--border-hairline)]" />

          {/* Instance list */}
          <div className="flex flex-col gap-1">
            <div className="px-2 text-[10.5px] font-medium uppercase tracking-wider text-[var(--ink-muted)] whitespace-nowrap overflow-hidden">
              Instances
            </div>
            {filteredInstances.length === 0 ? (
              <div className="px-2 py-2 text-[11.5px] text-[var(--ink-muted)] whitespace-nowrap overflow-hidden">
                No matching guests
              </div>
            ) : (
              filteredInstances.map((inst) => {
                const selected = selectedInstanceId === inst.id;
                return (
                  <button
                    key={inst.id}
                    type="button"
                    onClick={() => {
                      selectInstance(inst.id);
                      setActiveSection("instances");
                    }}
                    className="flex w-full items-center justify-between rounded-lg px-2 py-1.5 text-left transition-colors cursor-pointer overflow-hidden"
                    style={{
                      backgroundColor: selected ? "var(--bg-hover)" : "transparent",
                      border: selected ? "1px solid var(--border-hairline)" : "1px solid transparent",
                    }}
                  >
                    <span className="flex items-center gap-2 min-w-0">
                      <span
                        aria-hidden="true"
                        className="h-1.5 w-1.5 rounded-full shrink-0"
                        style={{
                          backgroundColor:
                            inst.state === "Running"
                              ? "var(--accent-emerald)"
                              : "var(--ink-muted)",
                        }}
                      />
                      <span className="text-[12.5px] font-medium whitespace-nowrap overflow-hidden text-[var(--ink-primary)]">
                        {inst.name}
                      </span>
                    </span>
                    <span className="font-mono text-[10px] tabular-nums whitespace-nowrap overflow-hidden text-[var(--ink-muted)]">
                      API {inst.androidApi}
                    </span>
                  </button>
                );
              })
            )}
          </div>
        </div>
      </div>

      {/* Interactive right seam drag handle (also stays anchored to collapsed 52px rail edge!) */}
      <div
        role="separator"
        aria-orientation="vertical"
        aria-label="Resize sidebar"
        data-testid="sidebar-drag-handle"
        onPointerEnter={() => setSeamHovered(true)}
        onPointerLeave={() => setSeamHovered(false)}
        onPointerDown={handleSeamPointerDown}
        onPointerMove={handleSeamPointerMove}
        onPointerUp={finishDrag}
        onPointerCancel={finishDrag}
        className="absolute top-0 bottom-0 right-[-5px] z-50 flex w-[10px] items-center justify-center touch-none"
        style={{ cursor: "ew-resize" }}
      >
        <span
          aria-hidden="true"
          className="rounded-full transition-opacity duration-150"
          style={{
            width: "3px",
            height: seamHovered || dragging ? "44px" : "24px",
            opacity: seamHovered || dragging || isCollapsed ? 0.9 : 0,
            backgroundColor: dragging ? "var(--accent-emerald)" : "var(--ink-secondary)",
            boxShadow: dragging ? "0 0 8px rgba(0,255,136,0.45)" : "none",
          }}
        />
      </div>
    </aside>
  );
}
