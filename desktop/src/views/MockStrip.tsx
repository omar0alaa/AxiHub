import { Bell, BellRing, Check, ChevronDown, ClipboardCopy, FileDown, FlaskConical, Link2, MonitorSmartphone, Timer, UserPlus, Wifi, WifiOff } from "lucide-react";
import { useReducer } from "react";
import { fakeDeviceId } from "../api/mock/ids";
import { isMockHub, type PeerOutcome } from "../api/mock/MockHub";
import { isMockScreen, type MockPhoneLink, type MockTabletLink } from "../api/mock/MockScreen";
import { orderPaired } from "../lib/devices";
import { useHub, useHubContext } from "../state/hub";
import { Menu, MenuGroup, MenuItem, useMenu } from "../ui/Menu";
import { ICON_STROKE } from "../ui/primitives";

const OUTCOMES: { value: PeerOutcome | null; label: string }[] = [
  { value: null, label: "Per device (default)" },
  { value: "accept", label: "The other device accepts" },
  { value: "decline", label: "The other device declines" },
  { value: "no_answer", label: "Nobody answers (expires)" },
  { value: "unreachable", label: "It cannot be reached" },
];

/**
 * Shown on every screen while the mock backend runs, so simulated devices are
 * never mistaken for real ones. Its menu drives the simulation for review.
 */
export function MockStrip() {
  const { api, fallbackReason, screen } = useHubContext();
  const paired = useHub((s) => s.paired);
  const { open, pos, toggle, buttonRef, close } = useMenu();
  const [, refresh] = useReducer((n: number) => n + 1, 0);
  if (!isMockHub(api)) return null;

  const run = (fn: () => void) => () => {
    fn();
    close();
    refresh();
  };
  const next = api.getNextOutcome();
  const p2 = api.phase2;
  const phoneId = fakeDeviceId("phone");
  const phone = paired.find((d) => d.id === phoneId);
  const tablet = paired.find((d) => d.id === fakeDeviceId("tablet"));
  const icon = (I: typeof Bell) => <I strokeWidth={ICON_STROKE} />;
  const ms = isMockScreen(screen) ? screen : null;
  const check = (on: boolean) => (
    <span className="menu__check" aria-hidden="true">
      {on ? <Check strokeWidth={ICON_STROKE} /> : null}
    </span>
  );
  const PHONE_LINKS: { value: MockPhoneLink; label: string }[] = [
    { value: "off", label: "Wireless debugging off" },
    { value: "pairing", label: "Pairing dialog open (code 123456)" },
    { value: "unauthorized", label: "Pairing lost" },
    { value: "connected", label: "Connected" },
  ];
  const TABLET_LINKS: { value: MockTabletLink; label: string }[] = [
    { value: "unplugged", label: "Unplugged" },
    { value: "prompt", label: "Plugged in, waiting for Allow" },
    { value: "unknown", label: "Plugged in, not recognised" },
    { value: "connected", label: "Connected" },
  ];

  return (
    <div className="mock-strip" role="note" aria-label="Mock data">
      <FlaskConical className="mock-strip__icon" strokeWidth={ICON_STROKE} aria-hidden="true" />
      <p className="mock-strip__text">
        <strong>Mock data.</strong> <span className="mock-strip__long">Simulated devices; nothing leaves this computer.</span>
        {fallbackReason ? <span className="mock-strip__reason"> {fallbackReason}</span> : null}
      </p>
      <button
        ref={buttonRef}
        type="button"
        className="mock-strip__button"
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={toggle}
      >
        Simulate
        <ChevronDown strokeWidth={ICON_STROKE} aria-hidden="true" />
      </button>
      <Menu open={open} pos={pos} anchor={buttonRef} onClose={close} label="Simulate">
        <MenuGroup label="Requests from other devices">
          <MenuItem icon={icon(UserPlus)} onSelect={run(() => api.simulateIncomingRequest("code"))}>
            Pairing request with a code
          </MenuItem>
          <MenuItem icon={icon(UserPlus)} onSelect={run(() => api.simulateIncomingRequest("token"))}>
            Someone scans this device&rsquo;s code
          </MenuItem>
          <MenuItem icon={icon(Timer)} onSelect={run(() => api.expireActiveSessions())}>
            Expire open requests now
          </MenuItem>
        </MenuGroup>
        {p2 && phone ? (
          <>
            <MenuGroup label={`Notifications on ${phone.name}`}>
              <MenuItem icon={icon(Bell)} onSelect={run(() => p2.simulateNotificationKind(phoneId, "message"))}>
                A message (with reply)
              </MenuItem>
              <MenuItem icon={icon(Bell)} onSelect={run(() => p2.simulateNotificationKind(phoneId, "call"))}>
                An incoming call
              </MenuItem>
              <MenuItem icon={icon(Bell)} onSelect={run(() => p2.simulateNotificationKind(phoneId, "delivery"))}>
                A delivery update
              </MenuItem>
              <MenuItem icon={icon(Bell)} onSelect={run(() => p2.simulateNotificationKind(phoneId, "calendar"))}>
                A calendar reminder
              </MenuItem>
              <MenuItem icon={icon(Bell)} onSelect={run(() => p2.simulateNotificationKind(phoneId, "no_history"))}>
                From an app set to No history
              </MenuItem>
              <MenuItem icon={icon(Bell)} onSelect={run(() => p2.simulateNotificationKind(phoneId, "off"))}>
                From an app set to Off (nothing arrives)
              </MenuItem>
              <MenuItem icon={icon(Bell)} onSelect={run(() => p2.simulateDismissOnSource(phoneId))}>
                The oldest is dismissed on the phone
              </MenuItem>
            </MenuGroup>
            <MenuGroup label="Clipboard, files and links">
              <MenuItem icon={icon(ClipboardCopy)} onSelect={run(() => p2.simulateClipboard(phoneId, "text"))}>
                Text copied on {phone.name}
              </MenuItem>
              <MenuItem icon={icon(ClipboardCopy)} onSelect={run(() => p2.simulateClipboard(phoneId, "image"))}>
                An image copied on {phone.name}
              </MenuItem>
              <MenuItem icon={icon(FileDown)} onSelect={run(() => p2.simulateIncomingTransfer(phoneId))}>
                {phone.name} sends files
              </MenuItem>
              <MenuItem icon={icon(FileDown)} onSelect={run(() => p2.simulateIncomingTransfer(phoneId, { ask: true }))}>
                {phone.name} sends files that need your OK
              </MenuItem>
              <MenuItem kind="checkbox" checked={p2.getDeclineNext()} onSelect={run(() => p2.setDeclineNext(!p2.getDeclineNext()))}>
                <span className="menu__check" aria-hidden="true">
                  {p2.getDeclineNext() ? <Check strokeWidth={ICON_STROKE} /> : null}
                </span>
                The next files sent are declined
              </MenuItem>
              <MenuItem icon={icon(Link2)} onSelect={run(() => p2.simulateIncomingLink(phoneId))}>
                {phone.name} sends a link
              </MenuItem>
            </MenuGroup>
            <MenuGroup label="Ring">
              <MenuItem icon={icon(BellRing)} onSelect={run(() => p2.simulateRingRequest(phoneId))}>
                {phone.name} rings this computer
              </MenuItem>
              <MenuItem icon={icon(BellRing)} onSelect={run(() => p2.simulateRingStopped(phoneId))}>
                {phone.name} stops the ringing
              </MenuItem>
              <MenuItem icon={icon(BellRing)} onSelect={run(() => p2.simulateRingEndedOnDevice(phoneId))}>
                {phone.name} is silenced after you rang it
              </MenuItem>
            </MenuGroup>
          </>
        ) : null}
        {ms ? (
          <>
            <MenuGroup label="Android screens">
              <MenuItem kind="checkbox" checked={ms.toolsInstalled()} onSelect={run(() => ms.setToolsInstalled(!ms.toolsInstalled()))}>
                {check(ms.toolsInstalled())}
                Screen tools installed
              </MenuItem>
              <MenuItem kind="checkbox" checked={ms.hasConflict()} onSelect={run(() => ms.setConflict(!ms.hasConflict()))}>
                {check(ms.hasConflict())}
                Another adb version is in the way
              </MenuItem>
              <MenuItem icon={icon(FileDown)} onSelect={run(() => ms.setFailNextDownload(true))}>
                The next download fails halfway
              </MenuItem>
              {phone ? (
                <>
                  <MenuItem icon={icon(MonitorSmartphone)} onSelect={run(() => ms.simulateWindowClosed(phoneId))}>
                    {phone.name}&rsquo;s screen window is closed
                  </MenuItem>
                  <MenuItem icon={icon(MonitorSmartphone)} onSelect={run(() => ms.simulateRestart(phoneId))}>
                    {phone.name} restarts
                  </MenuItem>
                  <MenuItem icon={icon(Check)} onSelect={run(() => ms.simulateDeveloperOption())}>
                    {phone.name}: &ldquo;Disable permission monitoring&rdquo; on
                  </MenuItem>
                </>
              ) : null}
            </MenuGroup>
            {phone ? (
              <MenuGroup label={`${phone.name} over Wi-Fi`}>
                {PHONE_LINKS.map((o) => (
                  <MenuItem key={o.value} kind="radio" checked={ms.getPhoneLink() === o.value} onSelect={run(() => ms.setPhoneLink(o.value))}>
                    {check(ms.getPhoneLink() === o.value)}
                    {o.label}
                  </MenuItem>
                ))}
              </MenuGroup>
            ) : null}
            {tablet ? (
              <MenuGroup label={`${tablet.name} on a cable`}>
                {TABLET_LINKS.map((o) => (
                  <MenuItem key={o.value} kind="radio" checked={ms.getTabletLink() === o.value} onSelect={run(() => ms.setTabletLink(o.value))}>
                    {check(ms.getTabletLink() === o.value)}
                    {o.label}
                  </MenuItem>
                ))}
              </MenuGroup>
            ) : null}
          </>
        ) : null}
        <MenuGroup label="Next pairing attempt">
          {OUTCOMES.map((o) => (
            <MenuItem key={o.label} kind="radio" checked={next === o.value} onSelect={run(() => api.setNextOutcome(o.value))}>
              <span className="menu__check" aria-hidden="true">
                {next === o.value ? <Check strokeWidth={ICON_STROKE} /> : null}
              </span>
              {o.label}
            </MenuItem>
          ))}
        </MenuGroup>
        <MenuGroup label="Devices">
          {orderPaired(paired).map((d) => (
            <MenuItem key={d.id} icon={d.state === "offline" ? icon(Wifi) : icon(WifiOff)} onSelect={run(() => api.toggleOnline(d.id))}>
              {d.state === "offline" ? `Bring ${d.name} online` : `Take ${d.name} offline`}
            </MenuItem>
          ))}
          <MenuItem kind="checkbox" checked={api.isNearbyHidden()} onSelect={run(() => api.setNearbyHidden(!api.isNearbyHidden()))}>
            <span className="menu__check" aria-hidden="true">
              {api.isNearbyHidden() ? <Check strokeWidth={ICON_STROKE} /> : null}
            </span>
            Hide unpaired nearby devices
          </MenuItem>
        </MenuGroup>
      </Menu>
    </div>
  );
}
