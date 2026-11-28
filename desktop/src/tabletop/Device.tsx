/**
 * A device drawn as the object it is (DESIGN.md section 3): parts composed from its model spec at the desk's
 * scale `k`, the glass with its face, a live layer for a running screen, and the two shadows it casts.
 * Every colour comes from a token, so both themes work. Lifting moves only `.dv-body` (and scales the
 * contact shadow), so the object looks raised, not moved.
 */
import { forwardRef, type CSSProperties, type HTMLAttributes, type ReactNode, type Ref } from "react";
import { measure, shadowSize, topOffset, bbox, type Drawable, type Geometry } from "./models";

const px = (v: number) => `${Math.round(v * 100) / 100}px`;

function Box({ cls, x, y, w, h, r, bg }: { cls: string; x: number; y: number; w: number; h: number; r: number | string; bg?: string }) {
  const style: CSSProperties = { left: px(x), top: px(y), width: px(w), height: px(h), borderRadius: typeof r === "string" ? r : px(r) };
  if (bg) style.background = `var(${bg})`;
  return <div className={`dv-part ${cls}`} style={style} />;
}

function Parts({ g }: { g: Geometry }) {
  const { m, s } = g;
  const [fw, fh] = m.frame;
  const b = bbox(m);
  const top = topOffset(m);
  const fx = b.fx;
  const out: ReactNode[] = [];
  if (m.kind === "desktop" && m.tower && m.stand) {
    const t = m.tower;
    const st = m.stand;
    const footY = b.h - st.foot[1];
    const tx = fw + t.gap;
    const ty = b.h - t.h;
    out.push(<Box key="tower" cls="dv-tower" x={tx * s} y={ty * s} w={t.w * s} h={t.h * s} r={3.2 * s} bg={m.body} />);
    out.push(<Box key="led" cls="dv-tower-led" x={(tx + t.w / 2 - 3) * s} y={(ty + 16) * s} w={6 * s} h={6 * s} r="50%" />);
    out.push(<Box key="vent" cls="dv-tower-vent" x={(tx + 22) * s} y={(ty + t.h - 120) * s} w={(t.w - 44) * s} h={84 * s} r={2 * s} />);
    out.push(<Box key="neck" cls="dv-neck" x={(fw / 2 - st.neck[0] / 2) * s} y={(fh - 6) * s} w={st.neck[0] * s} h={(footY - fh + 6) * s} r={2 * s} />);
    out.push(<Box key="foot" cls="dv-foot" x={(fw / 2 - st.foot[0] / 2) * s} y={footY * s} w={st.foot[0] * s} h={st.foot[1] * s} r={`${px(2 * s)} ${px(2 * s)} ${px(5 * s)} ${px(5 * s)}`} />);
    out.push(<Box key="frame" cls="dv-frame" x={0} y={0} w={fw * s} h={fh * s} r={m.corner * s} bg={m.body} />);
    out.push(<Box key="chin" cls="dv-chin-mark" x={(fw / 2 - 9) * s} y={(fh - 11) * s} w={18 * s} h={2.2 * s} r={s} />);
  } else if (m.kind === "laptop" && m.base) {
    const bs = m.base;
    const bx = (b.w - bs.w) / 2;
    const by = b.h - bs.h;
    if (m.commbar)
      out.push(
        <Box key="commbar" cls="dv-commbar" x={(fx + fw / 2 - m.commbar.w / 2) * s} y={0} w={m.commbar.w * s} h={(m.commbar.h + 3) * s} r={`${px(2.4 * s)} ${px(2.4 * s)} 0 0`} bg={m.body} />,
      );
    out.push(<Box key="frame" cls="dv-frame" x={fx * s} y={top * s} w={fw * s} h={fh * s} r={`${px(m.corner * s)} ${px(m.corner * s)} ${px(s)} ${px(s)}`} bg={m.body} />);
    out.push(<Box key="base" cls="dv-base" x={bx * s} y={by * s} w={bs.w * s} h={bs.h * s} r={`${px(1.6 * s)} ${px(1.6 * s)} ${px(5 * s)} ${px(5 * s)}`} bg={m.baseBody ?? m.body} />);
    out.push(<Box key="deck" cls={`dv-deck${m.baseBody === "--alu" ? " dv-deck--alu" : ""}`} x={(bx + 3) * s} y={by * s} w={(bs.w - 6) * s} h={bs.top * s} r={s} />);
    out.push(<Box key="notch" cls="dv-notch" x={(b.w / 2 - 30) * s} y={(b.h - 3.2) * s} w={60 * s} h={2.2 * s} r={`0 0 ${px(2 * s)} ${px(2 * s)}`} />);
    if (m.trackpoint) out.push(<Box key="tp" cls="dv-trackpoint" x={(b.w / 2 - 2.4) * s} y={(by + bs.top / 2 - 1.4) * s} w={4.8 * s} h={2.8 * s} r="50%" />);
    if (m.logo) out.push(<Box key="logo" cls="dv-lid-logo" x={(fx + 14) * s} y={(top + fh - 10) * s} w={26 * s} h={3 * s} r={s} />);
  } else {
    (m.buttons ?? []).forEach((bt, i) => {
      if (bt.side === "l") out.push(<Box key={`b${i}`} cls={`dv-btn${bt.slider ? " dv-slider" : ""}`} x={0} y={(top + bt.at) * s} w={1.4 * s} h={bt.len * s} r={0.6 * s} bg={m.body} />);
      if (bt.side === "r") out.push(<Box key={`b${i}`} cls="dv-btn" x={(fx + fw - 0.4) * s} y={(top + bt.at) * s} w={1.4 * s} h={bt.len * s} r={0.6 * s} bg={m.body} />);
      if (bt.side === "t") out.push(<Box key={`b${i}`} cls="dv-btn" x={(fx + bt.at) * s} y={0} w={bt.len * s} h={1.6 * s} r={0.6 * s} bg={m.body} />);
    });
    out.push(<Box key="frame" cls="dv-frame" x={fx * s} y={top * s} w={fw * s} h={fh * s} r={m.corner * s} bg={m.body} />);
  }
  if (m.cam) out.push(<Box key="cam" cls="dv-cam" x={(fx + fw / 2 - m.cam.d / 2) * s} y={(top + m.cam.y - m.cam.d / 2) * s} w={m.cam.d * s} h={m.cam.d * s} r="50%" />);
  return <>{out}</>;
}

export interface DeviceProps {
  device: Drawable & { id: string; state?: string };
  k: number;
  ghost?: boolean;
  /** The face (absent for ghosts). */
  face?: ReactNode;
  /** The live layer's content (a canvas); empty hides the layer. */
  live?: ReactNode;
  /** Glass is off (asleep): the reflection at full strength. */
  off?: boolean;
  /** A live picture is showing: the reflection goes. */
  isLive?: boolean;
  /** Extra layers inside the glass (the "screen stopped" overlay, the wake flash, the fingertip). */
  overlay?: ReactNode;
  bodyRef?: Ref<HTMLDivElement>;
  shadowRef?: Ref<HTMLElement>;
  screenRef?: Ref<HTMLDivElement>;
  liveRef?: Ref<HTMLDivElement>;
  screenProps?: HTMLAttributes<HTMLDivElement>;
  className?: string;
  style?: CSSProperties;
}

/** Draws a device. The root is `.dv`, sized to the object's bounding box. */
export const Device = forwardRef<HTMLDivElement, DeviceProps>(function Device(
  { device, k, ghost, face, live, off, isLive, overlay, bodyRef, shadowRef, screenRef, liveRef, screenProps, className, style },
  ref,
) {
  const g = measure(device, k);
  const { m, s } = g;
  const sh = shadowSize(g);
  const sc = g.screen;
  const punch = m.punch ? (
    <div
      className="dv-punch"
      style={{
        left: px(sc.w / 2 - (m.punch.d * s) / 2),
        top: px((m.punch.y - m.bezel.t) * s - (m.punch.d * s) / 2),
        width: px(m.punch.d * s),
        height: px(m.punch.d * s),
        borderRadius: "50%",
      }}
    />
  ) : null;
  const rootStyle = { width: px(g.w), height: px(g.h), "--shw": px(sh.w), "--shh": px(sh.h), ...style } as CSSProperties;
  return (
    <div ref={ref} className={`dv dv--${m.kind}${ghost ? " dv--ghost" : ""}${className ? ` ${className}` : ""}`} data-id={device.id} data-state={device.state} style={rootStyle}>
      <div className="dv-shadow" aria-hidden="true">
        <i ref={shadowRef as Ref<HTMLElement>} />
        <b />
      </div>
      <div className="dv-body" ref={bodyRef}>
        <Parts g={g} />
        <div
          {...screenProps}
          ref={screenRef}
          className={`dv-screen${off ? " is-off" : ""}${isLive ? " is-live" : ""}${screenProps?.className ? ` ${screenProps.className}` : ""}`}
          style={{ left: px(sc.x), top: px(sc.y), width: px(sc.w), height: px(sc.h), borderRadius: px(sc.r) }}
        >
          {ghost ? null : (
            <div className="dv-face" aria-hidden="true">
              {face}
            </div>
          )}
          <div className="dv-live" ref={liveRef}>
            {live}
          </div>
          {overlay}
          <div className="dv-glare" />
          {punch}
        </div>
      </div>
    </div>
  );
});
