/**
 * MOCK DATA: the apps and notifications the simulated phone and tablet produce. Names of real apps
 * are used because that is what a person sees in their own notifications; every person, number
 * and message here is made up.
 */
import type { NotificationAction, NotificationAppMode } from "../contract";

export interface AppFixture {
  app_id: string;
  app_name: string;
  /** The mode set on the source device. The sink only ever sees its effect. */
  mode: NotificationAppMode;
}

/**
 * Apps whose notifications carry an icon (the others show the monogram), with the colour of the
 * generated icon the mock serves for them. A real icon is a PNG fetched from the source device.
 */
export const MOCK_ICON_APPS: Record<string, { color: string; letter: string }> = {
  "com.whatsapp": { color: "#1f9d55", letter: "W" },
  "com.google.android.gm": { color: "#c5372c", letter: "M" },
  "com.google.android.calendar": { color: "#2a6fdb", letter: "31" },
  "com.dhl.exp.dhlmobile": { color: "#e0a800", letter: "D" },
};

export interface NotificationTemplate {
  app_id: string;
  title: string;
  text: string;
  actions: NotificationAction[];
}

const reply: NotificationAction = { id: "reply", label: "Reply", input: true };
const markRead: NotificationAction = { id: "mark_read", label: "Mark as read", input: false };

export const PHONE_APPS: AppFixture[] = [
  { app_id: "com.whatsapp", app_name: "WhatsApp", mode: "sync" },
  { app_id: "com.google.android.apps.messaging", app_name: "Messages", mode: "sync" },
  { app_id: "com.google.android.dialer", app_name: "Phone", mode: "sync" },
  { app_id: "com.google.android.gm", app_name: "Gmail", mode: "sync" },
  { app_id: "com.google.android.calendar", app_name: "Calendar", mode: "sync" },
  { app_id: "com.dhl.exp.dhlmobile", app_name: "DHL", mode: "sync" },
  { app_id: "com.example.bank", app_name: "Bank", mode: "no_history" },
  { app_id: "com.instagram.android", app_name: "Instagram", mode: "off" },
];

export const TABLET_APPS: AppFixture[] = [
  { app_id: "org.telegram.messenger", app_name: "Telegram", mode: "sync" },
  { app_id: "com.google.android.youtube", app_name: "YouTube", mode: "sync" },
  { app_id: "com.huawei.appmarket", app_name: "AppGallery", mode: "sync" },
  { app_id: "com.google.android.calendar", app_name: "Calendar", mode: "sync" },
];

export function message(app_id: string, title: string, text: string): NotificationTemplate {
  return { app_id, title, text, actions: [reply, markRead] };
}

const WHATSAPP = "com.whatsapp";
const SMS = "com.google.android.apps.messaging";
const DIALER = "com.google.android.dialer";
const GMAIL = "com.google.android.gm";
const CALENDAR = "com.google.android.calendar";
const DHL = "com.dhl.exp.dhlmobile";
const BANK = "com.example.bank";
const INSTAGRAM = "com.instagram.android";

/** What the phone's history is made of, cycled through for past days. */
export const PHONE_HISTORY: NotificationTemplate[] = [
  message(WHATSAPP, "Sam Carter", "Are we still on for tonight?"),
  message(SMS, "Lena", "Landed! Taking the train, home by 9"),
  { app_id: GMAIL, title: "Northwind Energy", text: "Your November statement is ready to view", actions: [{ id: "archive", label: "Archive", input: false }, reply] },
  { app_id: CALENDAR, title: "Team stand-up", text: "10:00 – 10:15 · Room 3", actions: [{ id: "snooze", label: "Snooze", input: false }] },
  message(WHATSAPP, "Family", "Mum: Dinner on Sunday at 7?"),
  { app_id: DIALER, title: "Missed call", text: "Yusuf", actions: [{ id: "call_back", label: "Call back", input: false }, { id: "message", label: "Message", input: false }] },
  { app_id: DHL, title: "Your parcel is on its way", text: "Shipment 7741 is with the courier. Delivery expected tomorrow.", actions: [] },
  message(SMS, "Dr. Patel's surgery", "Reminder: your appointment is on Tue 18 Nov at 09:30. Reply C to cancel."),
  message(WHATSAPP, "Lena", "Did you see the photos from Saturday?"),
  { app_id: GMAIL, title: "Rail tickets", text: "Your booking 4XK9Q is confirmed: London → Leeds, Fri 21 Nov", actions: [{ id: "archive", label: "Archive", input: false }, reply] },
  message(WHATSAPP, "Five-a-side", "Yusuf: Pitch booked for Thursday 8pm ⚽"),
  { app_id: CALENDAR, title: "Dentist", text: "Tomorrow 09:30 · High Street Dental", actions: [{ id: "snooze", label: "Snooze", input: false }] },
  message(SMS, "Sam Carter", "Running 10 min late, sorry!"),
  { app_id: DHL, title: "Delivered", text: "Shipment 7713 was delivered to your safe place (porch).", actions: [] },
];

/** New notifications that arrive while the mock runs, in turn. */
export const PHONE_STREAM: NotificationTemplate[] = [
  message(WHATSAPP, "Sam Carter", "Table's booked for 8 at the Thai place"),
  { app_id: DHL, title: "Out for delivery", text: "Shipment 7741 arrives today between 14:00 and 16:00.", actions: [] },
  message(SMS, "Lena", "Can you pick up milk on the way back?"),
  { app_id: CALENDAR, title: "Call with the landlord", text: "In 15 minutes · 16:30 – 17:00", actions: [{ id: "snooze", label: "Snooze", input: false }] },
  { app_id: DIALER, title: "Incoming call", text: "Mum", actions: [{ id: "answer", label: "Answer", input: false }, { id: "decline", label: "Decline", input: false }] },
  message(WHATSAPP, "Family", "Dad: Sent you the recipe"),
  { app_id: GMAIL, title: "GitHub", text: "[axihub] New comment on pull request #42", actions: [{ id: "archive", label: "Archive", input: false }, reply] },
];

/** What is active on the phone when the mock starts. */
export const PHONE_ACTIVE: NotificationTemplate[] = [
  message(WHATSAPP, "Sam Carter", "Are you coming to the pub quiz? We need you for the music round 🎵"),
  message(SMS, "Lena", "Remember the parcel is at the neighbour's"),
  { app_id: BANK, title: "Card payment code", text: "482 913 is your code for £24.90 at Corner Shop. Never share it.", actions: [] },
  { app_id: DHL, title: "Out for delivery", text: "Shipment 7741 arrives today between 14:00 and 16:00.", actions: [] },
];

export const PHONE_OFF_APP: NotificationTemplate = { app_id: INSTAGRAM, title: "lena.travels", text: "liked your photo", actions: [] };
export const PHONE_NO_HISTORY_APP: NotificationTemplate = {
  app_id: BANK,
  title: "Card payment code",
  text: "771 205 is your code for £9.40 at Station Café. Never share it.",
  actions: [],
};

export const TABLET_HISTORY: NotificationTemplate[] = [
  message("org.telegram.messenger", "Book club", "Priya: Next month: The Remains of the Day"),
  { app_id: "com.google.android.youtube", title: "New from Kurzgesagt", text: "What If You Fell Into a Black Hole?", actions: [] },
  { app_id: "com.huawei.appmarket", title: "3 apps updated", text: "AxiHub, Telegram and Maps were updated", actions: [] },
  { app_id: "com.google.android.calendar", title: "Yoga", text: "18:00 – 19:00 · Studio", actions: [{ id: "snooze", label: "Snooze", input: false }] },
  message("org.telegram.messenger", "Priya", "Chapter 4 is so good"),
];

export const TABLET_ACTIVE: NotificationTemplate[] = [message("org.telegram.messenger", "Book club", "Priya: Who is bringing snacks on Thursday?")];

/** What a device "missed" while it was apart, delivered as backfill on reconnect. */
export const TABLET_BACKFILL: NotificationTemplate[] = [
  { app_id: "com.google.android.youtube", title: "New from Veritasium", text: "The Surprising Genius of Sewer Systems", actions: [] },
  message("org.telegram.messenger", "Priya", "Snacks sorted, see you Thursday"),
];

export const PHONE_BACKFILL: NotificationTemplate[] = [
  message(SMS, "Lena", "Call me when you're free"),
  { app_id: GMAIL, title: "Northwind Energy", text: "Payment received, thank you", actions: [{ id: "archive", label: "Archive", input: false }, reply] },
];
