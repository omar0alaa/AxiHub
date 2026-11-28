/**
 * MOCK. The "Mock data" menu in the top bar, shown only with the mock backend (it stands in for the
 * prototype's Prototype menu): it says the data is simulated, and drives what would come from devices.
 */
import { useRef } from "react";
import { fakeDeviceId } from "../api/mock/ids";
import { isMockHub } from "../api/mock/MockHub";
import type { MockScreen } from "../api/mock/MockScreen";
import { useNav } from "../app/nav";
import { motionPref, setMotion, setTheme, themePref } from "../app/prefs";
import { useLiveStore } from "../live/context";
import { mockSource } from "../live/players";
import { useHubContext } from "../state/hub";
import { Icon } from "../ui/icons";
import { useMenu, type MenuItem } from "../ui/Menu";

function reloadWith(params: Record<string, string>) {
  const u = new URL(window.location.href);
  for (const [k, v] of Object.entries(params)) {
    if (v) u.searchParams.set(k, v);
    else u.searchParams.delete(k);
  }
  window.location.href = u.toString();
}

export function MockMenu() {
  const { api, screen } = useHubContext();
  const live = useLiveStore();
  const { route, go } = useNav();
  const menu = useMenu();
  const btn = useRef<HTMLButtonElement>(null);
  if (!isMockHub(api)) return null;
  const p2 = api.phase2;
  const ms = screen as MockScreen;
  const phone = fakeDeviceId("phone");
  const tablet = fakeDeviceId("tablet");
  const laptop = fakeDeviceId("laptop");
  const shown = route.view === "device" ? route.id : phone;
  const dark = document.documentElement.dataset.theme ? document.documentElement.dataset.theme === "dark" : window.matchMedia("(prefers-color-scheme: dark)").matches;

  const items: MenuItem[] = [
    { group: "Things that happen", label: "A notification arrives on Pixel phone", run: () => p2?.simulateNotificationKind(phone, "message") },
    { group: "Things that happen", label: "Pixel phone sends 2 photos", hint: "saved", run: () => p2?.simulateIncomingTransfer(phone, { names: ["IMG_2041.jpg", "IMG_2042.jpg"] }) },
    { group: "Things that happen", label: "Pixel phone sends 2 photos", hint: "asking", run: () => p2?.simulateIncomingTransfer(phone, { ask: true, names: ["IMG_2041.jpg", "IMG_2042.jpg"] }) },
    { group: "Things that happen", label: "Pixel phone sends a link", run: () => p2?.simulateIncomingLink(phone) },
    { group: "Things that happen", label: "Pixel phone copies something", run: () => p2?.simulateClipboard(phone, "text") },
    { group: "Things that happen", label: "Pixel phone rings this PC", run: () => p2?.simulateRingRequest(phone) },
    { group: "Things that happen", label: "A computer asks to pair", run: () => void api.set_pairing_open(true).then(() => api.simulateIncomingRequest("code")) },
    { group: "Things that happen", label: "Sending a file fails", run: () => void api.send_files(tablet, ["C:\\Users\\you\\Videos\\Rules fail.mp4"]) },
    { group: "Things that happen", label: "Pixel phone goes to sleep or wakes", run: () => api.toggleOnline(phone) },
    { group: "Things that happen", label: "Linux laptop goes to sleep or wakes", run: () => api.toggleOnline(laptop) },
    { group: "Messages, calls and media", label: "A text arrives on Pixel phone", run: () => api.phase3?.simulateIncomingText() },
    { group: "Messages, calls and media", label: "A call comes in on Pixel phone", run: () => api.phase3?.simulateIncomingCall() },
    { group: "Messages, calls and media", label: "Pixel phone stops playing", run: () => api.phase3?.stopMedia(phone) },
    { group: "Messages, calls and media", label: "Pixel phone stops sharing its screen", run: () => api.phase3?.simulateScreenEnd(phone) },
    { group: "The screen", label: "The screen connection drops", run: () => mockSource.players.get(`mock-${shown}`)?.simulateDrop() },
    { group: "The screen", label: "Its own screen goes off", run: () => mockSource.players.get(`mock-${shown}`)?.simulateSleep(true) },
    { group: "The screen", label: ms.getPhoneLink() === "connected" ? "Pixel phone: Wireless debugging off" : "Pixel phone: Wireless debugging on", run: () => ms.setPhoneLink(ms.getPhoneLink() === "connected" ? "off" : "connected") },
    { group: "The screen", label: ms.getTabletLink() === "connected" ? "MatePad tablet: unplug the cable" : "MatePad tablet: plug the cable in", run: () => ms.setTabletLink(ms.getTabletLink() === "connected" ? "unplugged" : "connected") },
    { group: "The screen", label: "MatePad tablet asks Allow USB debugging?", run: () => ms.setTabletLink("prompt") },
    { group: "The screen", label: ms.toolsInstalled() ? "Remove the screen tools" : "Install the screen tools", run: () => ms.setToolsInstalled(!ms.toolsInstalled()) },
    { group: "The screen", label: "The next screen tools download fails", run: () => ms.setFailNextDownload(true) },
    { group: "The screen", label: ms.hasConflict() ? "The other Android tool goes away" : "Another Android tool is in the way", run: () => ms.setConflict(!ms.hasConflict()) },
    { group: "The screen", label: "Pop Pixel phone and MatePad tablet out, side by side", run: () => {
      ms.setTabletLink("connected");
      void live.popOut(phone, { name: "Pixel phone", kind: "phone" });
      window.setTimeout(() => void live.popOut(tablet, { name: "MatePad tablet", kind: "tablet" }), 300);
    } },
    { group: "On the desk", label: "Only this PC (first run)", run: () => reloadWith({ count: "1", view: "" }) },
    { group: "On the desk", label: "2 devices", run: () => reloadWith({ count: "2" }) },
    { group: "On the desk", label: "4 devices", run: () => reloadWith({ count: "" }) },
    { group: "On the desk", label: "5 devices", run: () => reloadWith({ count: "5" }) },
    { group: "On the desk", label: "9 devices", run: () => reloadWith({ count: "9" }) },
    { group: "More screens", label: "Every problem on one page", run: () => go({ view: "errors" }) },
    { group: "More screens", label: "AxiHub couldn’t start", run: () => reloadWith({ mock: "fail" }) },
    { group: "More screens", label: "Platform checks", run: () => go({ view: "dev" }) },
    { group: "View", label: dark ? "Light theme" : "Dark theme", run: () => setTheme(dark ? "light" : "dark") },
    { group: "View", label: themePref() === "system" ? "Theme follows the system" : "Follow the system’s theme", run: () => setTheme("system") },
    { group: "View", label: motionPref() === "reduced" ? "Full motion" : "Reduced motion", run: () => setMotion(motionPref() === "reduced" ? "system" : "reduced") },
  ];
  return (
    <>
      <button ref={btn} className="chip mockchip" type="button" aria-haspopup="menu" aria-expanded={menu.isOpen} onClick={() => btn.current && menu.open(btn.current, items)}>
        <Icon name="sliders" size={16} />
        Mock data
      </button>
      {menu.node}
    </>
  );
}
