# Endpoint Intelligence 0.1.0-alpha.7 — تشغيل سريع / Quick run

نسخة ألفا للتجربة على Windows 11 x64. غير موقعة رقميًا، فـ SmartScreen
هيحذّرك أول مرة (More info ← Run anyway). التحقق على جهاز ويندوز حقيقي
لسه ما اكتملش — ملاحظاتك ولقطاتك هي الخطوة الجاية.

Alpha build for trying on Windows 11 x64. Unsigned, so SmartScreen will
warn on first run (More info → Run anyway). Real-Windows verification
is still pending — your findings and screenshots are the next step.

## المحتويات / Contents

- `endpoint-intelligence-service.exe` — الخدمة (وضع كونسول أو خدمة ويندوز)
- `endpoint-intelligence-desktop.exe` — الواجهة (تحتاج WebView2، موجود
  افتراضيًا في Windows 11)
- `endpoint-intelligence-installer.exe` — أداة تثبيت/إزالة الخدمة
- `SHA256SUMS.txt` + `manifest.json` — بصمات الملفات للتحقق

## التشغيل من غير تثبيت (المطلوب أولًا) / Run without installing (do this first)

1. فك ضغط الـ zip في مجلد عادي، وافتح PowerShell جواه.
   Unzip anywhere and open PowerShell inside the folder.
2. شغّل الخدمة في وضع الكونسول، وخلّي البيانات جوه نفس المجلد:
   Run the service in console mode, keeping data in this folder:

   ```powershell
   $env:EI_DATA_DIR = "$PWD\data"
   $env:EI_DATABASE_PATH = "$PWD\data\endpoint-intelligence.db"
   .\endpoint-intelligence-service.exe console
   ```

   سيب النافذة دي شغالة. / Leave this window running.
3. في نافذة تانية أو بالدبل كليك، شغّل الواجهة:
   In another window (or double-click), start the desktop app:

   ```powershell
   .\endpoint-intelligence-desktop.exe
   ```

4. إيقاف التجربة: اقفل الواجهة، وبعدين Ctrl+C في نافذة الخدمة.
   To stop: close the desktop app, then Ctrl+C in the service window.

## إيه اللي تبص عليه (تجربة التنقل بالرسم البياني) / What to check (graph navigation retest)

Alpha.7 دي من فرع `feature/graph-first-ux` (إعادة تصميم Graph-First)،
مش من `main`. Alpha.6 لسه هي نسخة `main`، لكن لتجربة الواجهة الجديدة
استخدم Alpha.7 — وشغّل الخدمة والواجهة من نفس الـ zip مع بعض، في وضع
الكونسول، من غير تثبيت.

Alpha.7 is built from the `feature/graph-first-ux` branch (Graph-First
UX redesign), not from `main`. Alpha.6 remains the `main` build, but
for testing the new interface use alpha.7 — run the service and
desktop from this same zip together, in console mode, no install.

خطوات إعادة الاختبار / Retest steps:

1. افتح التطبيق: المفروض تشوف رسم الجهاز (Device) في النص وحوله
   مجموعات (Processes / Network / Files / Services / Resources)
   بعدّاداتها — من غير sidebar ولا جدول ولا لوحة تفاصيل ثابتة.
   Open the app: the Device graph should dominate, with counted
   groups (Processes / Network / Files / Services / Resources)
   around it — no sidebar, no table, no permanent inspector.
2. دوس Processes ← دوس أي عملية (process): هتدخل الرسم الخاص بيها
   (الأب "Started by"، الأولاد، الشبكة، الملفات، الخدمات).
   Click Processes → click a process: you enter its own graph
   (parent "Started by", children, network, files, services).
3. من رسم العملية دوس Network ← دوس اتصال (connection) ← دوس نقطة
   النهاية (endpoint): كل دوسة تدخّلك رسم الكيان نفسه.
   From the process graph click Network → click a connection →
   click the endpoint: each click enters that entity's own graph.
4. دوس Back خطوة خطوة: كل مرة لازم ترجع للرسم اللي قبله بالظبط
   (نفس الزوم والمكان والفلاتر). وجرّب الـ breadcrumb فوق للرجوع
   لأي مستوى سابق مباشرة.
   Press Back step by step: each press must restore the previous
   graph exactly (same zoom, pan and filters). Also try the
   breadcrumb at the top to jump to any earlier level.
5. افتح Activity (الشريط الزمني تحت): الأحداث تظهر كعلامات،
   والدوس على حدث ينقّلك لرسم الكيان المرتبط بيه؛ جرّب المؤشر
   التاريخي والتشغيل (playback) والرجوع لـ Live.
   Open Activity (the time rail): events appear as markers;
   clicking an event navigates to its entity graph; try the
   historical cursor, playback, and returning to Live.
6. دوس AI Help: هتفتح لوحة سياقية للكيان الحالي (مش لوحة ثابتة).
   جرّب "Explain this node" وتوليد البرومبت؛ الـ Cloud AI لازم
   يفضل مقفول لحد ما توافق صراحة.
   Click AI Help: a contextual sheet for the current entity opens
   (not a permanent panel). Try "Explain this node" and prompt
   generation; Cloud AI must stay disabled until you explicitly
   consent.
7. بدّل اللغة للعربي (RTL) وارجع للإنجليزي، وجرّب البحث عن عملية
   بالاسم والدوس على النتيجة للتنقل لرسمها.
   Toggle Arabic (RTL) and back to English; search for a process
   by name and click the result to navigate into its graph.
8. افتح واقفل برنامج (مثلًا Notepad) واتصال شبكة، وشوف الأحداث
   ودرجة الإسناد (مؤكد/مستنتج/غير معروف) — القيم غير المعروفة
   لازم تظهر "غير معروف" مش أرقام مخترعة.
   Open/close an app (e.g. Notepad) and a network connection;
   check events and attribution labels (exact/inferred/unknown) —
   unknown values must say "unknown", never invented numbers.
9. أي رسائل صلاحيات أو أخطاء في نافذة الخدمة، واستهلاك المعالج
   والذاكرة، ولقطات شاشة لأي حاجة شكلها غلط.
   Any permission errors in the service window, service CPU/RAM
   use, and screenshots of anything that looks wrong.

## تثبيت الخدمة (مش دلوقتي) / Installing the service (not yet)

ما تثبّتش الخدمة إلا بموافقة صريحة وبعد نجاح تجربة الكونسول، ويفضل
في VM ويندوز معزولة. الخدمة بتتسجل بحساب LocalService (مش LocalSystem).

Do not install the service without explicit approval and a successful
console-mode trial; prefer an isolated Windows VM. The service registers
as LocalService (never silently LocalSystem).

## حدود معروفة في الألفا / Known alpha limitations

- أحداث ETW من غير فك كامل للحمولة؛ فقدان الأحداث بيتحسب ويظهر.
- الاتصالات لقطات دورية، فالاتصالات قصيرة العمر ممكن تفوت؛ أسماء
  DNS غير مرصودة؛ عدد البايتات غير متاح من مصدر الجداول.
- إسناد نشاط الملفات لعملية غير معروف حاليًا؛ مقاييس GPU غير مجموعة.
- الذكاء الاصطناعي السحابي والتحكم وحزم الشبكة مقفولين افتراضيًا.
- الملفات غير موقعة؛ المثبت الكامل (MSI) لسه ما اتبناش.

- ETW payloads not fully decoded yet; event loss is counted and shown.
- Connections are periodic snapshots; short-lived ones can be missed;
  DNS hostnames unobserved; byte counts unavailable from the tables.
- File activity has unknown process attribution; GPU not collected.
- Cloud AI, control actions and packet capture are off by default.
- Unsigned binaries; the full MSI installer is not built yet.
