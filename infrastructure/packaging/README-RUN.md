# Endpoint Intelligence 0.1.0-alpha — تشغيل سريع / Quick run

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

## إيه اللي تبص عليه / What to check

- حالة Live في الواجهة، وشجرة العمليات الحقيقية (أب/ابن).
- الاتصالات منسوبة لعملياتها، وأحداث الخط الزمني بتظهر.
- بدّل اللغة للعربي (RTL) وجرّب البحث والفلترة ولوحة التفاصيل.
- افتح واقفل برنامج (مثلًا Notepad) واتصال شبكة، وشوف الأحداث
  ودرجة الإسناد (مؤكد/مستنتج/غير معروف).
- أي رسائل صلاحيات أو أخطاء في نافذة الخدمة، واستهلاك المعالج
  والذاكرة للخدمة.
- لقطات شاشة مقارنة بالتصميم، وأي حاجة شكلها غلط.

- Live status, real parent/child process topology.
- Connections attributed to processes; timeline events appearing.
- Arabic RTL toggle, search/filter, details panel.
- Open/close an app (e.g. Notepad) and a network connection; check
  events and attribution labels (exact/inferred/unknown).
- Any permission errors in the service window; service CPU/RAM use.
- Screenshots vs the mockup, and anything that looks wrong.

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
