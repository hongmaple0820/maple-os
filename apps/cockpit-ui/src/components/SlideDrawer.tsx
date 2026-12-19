import React, { useEffect } from "react";

interface SlideDrawerProps {
  open: boolean;
  title: string;
  subtitle?: string;
  width?: number;
  testId?: string;
  onClose: () => void;
  headerActions?: React.ReactNode;
  footer?: React.ReactNode;
  children: React.ReactNode;
}

export const SlideDrawer: React.FC<SlideDrawerProps> = ({
  open,
  title,
  subtitle,
  width = 520,
  testId,
  onClose,
  headerActions,
  footer,
  children,
}) => {
  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        onClose();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, onClose]);

  if (!open) return null;

  return (
    <div
      className="slide-drawer-backdrop"
      role="presentation"
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <aside
        className="slide-drawer-panel"
        style={{ width: `min(${width}px, 94vw)` }}
        role="dialog"
        aria-modal="true"
        aria-label={title}
        data-testid={testId}
      >
        <header className="slide-drawer-head">
          <div style={{ minWidth: 0 }}>
            <h3 className="slide-drawer-title">{title}</h3>
            {subtitle && <div className="slide-drawer-sub mono">{subtitle}</div>}
          </div>
          <div style={{ display: "flex", alignItems: "center", gap: 6, flexShrink: 0 }}>
            {headerActions}
            <button
              type="button"
              className="md-btn sm"
              aria-label="Close drawer"
              onClick={onClose}
            >
              ✕
            </button>
          </div>
        </header>

        <div className="slide-drawer-body">{children}</div>

        {footer && <footer className="slide-drawer-foot">{footer}</footer>}
      </aside>
    </div>
  );
};
