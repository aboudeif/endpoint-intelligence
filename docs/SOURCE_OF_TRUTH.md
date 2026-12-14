<!--
GOVERNING DOCUMENT — SOURCE OF TRUTH
Pinned by Abdullah on 2026-12-13: this comprehensive plan (Product Vision,
System Architecture & Engineering Execution Plan) is the governing source of
truth for Endpoint Intelligence (OSP-2026-006). It supersedes the earlier
directive summary wherever they differ. The UI mockup
(docs/mockups/01-process-graph.png) is the visual contract.
The plan text below is reproduced verbatim as sent by Abdullah.
-->

Endpoint Intelligence

Product Vision, System Architecture & Engineering Execution Plan

Product Category: Windows Endpoint Intelligence Platform
Primary Platform: Windows 11 x64
Product Philosophy: Visual-first · Process-centric · Event-driven · Evidence-first · Local-first

Product Tagline:

See everything. Understand every action. Investigate anything.

---

1. Executive Summary

Endpoint Intelligence هو نظام متكامل لمراقبة وفهم وتحليل كل ما يحدث على جهاز Windows، من خلال نموذج بصري تفاعلي يربط العمليات والموارد والملفات والخدمات والاتصالات والشبكة والأحداث الزمنية في خريطة موحدة.

المنتج ليس Task Manager مطورًا، ولا Network Monitor تقليديًا، ولا مجرد أداة Security Monitoring.

إنه منصة توفر ثلاثة قدرات أساسية:

1. Visual Endpoint Topology: خريطة تفاعلية حية تمثل الجهاز وكل مكوناته وعلاقاتها.
2. Historical Activity Intelligence: سجل زمني مستمر لنشاط الجهاز، يسمح باستكشاف الأحداث وإعادة بناء ما حدث.
3. Intelligence & Investigation Engine: محرك تحليلي يربط الأحداث، ويفهم سلوك العمليات، ويكتشف الأنماط غير المعتادة، ويقدم أدلة وتفسيرات قابلة للتحقق.

بالإضافة إلى ذلك، يوفر النظام AI Integration محليًا أو سحابيًا، وPrompt Generation يسمح للمستخدم بتصدير سياق تحليلي موثق إلى أي نموذج ذكاء اصطناعي.

Product Vision

بناء طبقة ذكاء بصرية فوق نظام التشغيل، تجعل المستخدم قادرًا على فهم ما يحدث على جهازه، ولماذا يحدث، وما الذي يرتبط به، وماذا حدث في الماضي.

---

2. Product Principles

2.1 Visual-first

الخريطة هي واجهة المنتج الأساسية، وليست مجرد Visualization إضافية.

يجب أن يتمكن المستخدم من استكشاف الجهاز من خلال العقد والعلاقات، بدلًا من الاعتماد على جداول وقوائم تقليدية.

2.2 Process-centric

العملية هي نقطة الارتكاز الرئيسية في نموذج البيانات.

كل Process يجب أن تكون مرتبطة بهويتها، وخصائصها، واستهلاكها للموارد، وأحداثها، واتصالاتها، والملفات والخدمات المرتبطة بها.

2.3 Event-driven

كل نشاط يتم رصده يتحول إلى Event موحد، يمكن تخزينه وربطه وتحليله وعرضه تاريخيًا.

2.4 Evidence-first

كل استنتاج يجب أن يكون مرتبطًا بأدلة فعلية ومصادرها.

يجب الفصل بين:

- Observed Fact
- Derived Metric
- Correlation
- Inference
- AI-generated Hypothesis

2.5 Local-first

البيانات الخام تظل محليًا افتراضيًا.

أي مشاركة مع Cloud AI تحتاج موافقة صريحة من المستخدم.

2.6 Progressive Disclosure

عرض المعلومات تدريجيًا:

- صورة عامة للجهاز.
- تفاصيل العملية.
- تفاصيل الموارد والاتصالات.
- تفاصيل الأحداث والحزم والأدلة.

2.7 Safe by Default

المراقبة هي الوضع الافتراضي.

أي إجراء تحكمي يجب أن يكون محدودًا، موثقًا، وقابلًا للمراجعة والتراجع متى كان ذلك ممكنًا.

---

3. Product Experience

3.1 One Interactive Workspace

التطبيق يعتمد على Workspace واحدة، تتوسطها خريطة رسومية كبيرة، مع Ribbon علوي للتحكم في طريقة عرض واستكشاف البيانات.

لا نريد مجموعة كبيرة من النوافذ المستقلة التي تعرض معلومات متفرقة.

المكونات الأساسية:

- Ribbon Navigation
- Interactive Topology Canvas
- Contextual Node Details
- Timeline Dock
- Search & Filtering
- Breadcrumb Navigation
- Intelligence Actions

3.2 Ribbon Navigation

الأقسام الرئيسية:

1. Processes
2. Network
3. Files
4. Services
5. Resources
6. Timeline
7. Investigation
8. Control
9. AI Assistant

كل اختيار يغير منظور الخريطة أو نوع العلاقات المعروضة، مع الحفاظ على مساحة العمل الأساسية.

3.3 Visual Design System

الاتجاه البصري المعتمد:

- Clean Minimal Technical UI
- خلفية بيضاء أو رمادي فاتح جدًا.
- أزرق للعلاقات والتحديد والتفاعل.
- أخضر للحالة الطبيعية.
- أصفر للتحذيرات.
- أحمر للحالات الحرجة.
- بنفسجي وأنماط أخرى لتمييز أنواع العلاقات عند الحاجة.
- بدون Glassmorphism.
- بدون Gradients أو Glow مبالغ فيه.
- بدون ظلال ثقيلة.
- خطوط واضحة ومقروءة.
- أيقونات بسيطة ومتناسقة.

يدعم التطبيق:

- Windows Theme Synchronization.
- Light Mode.
- Dark Mode.
- Manual Override.

---

4. Interactive Endpoint Topology

هذا هو المكون الرئيسي للمنتج.

4.1 Topology Concept

كل عنصر في الجهاز يمثل Node.

كل تفاعل بين عنصرين يمثل Relationship.

كل نشاط يحدث يمثل Event.

كل مجموعة أحداث مرتبطة يمكن أن تنتج Investigation.

العناصر والعلاقات تتكون من:

- Processes
- Threads
- Modules
- Handles
- Memory Regions
- Files
- File Handles
- Registry Keys
- Services
- Drivers
- Devices
- Network Interfaces
- Sockets
- Connections
- Network Flows
- DNS Records
- Packets
- Users
- Sessions
- System Resources

4.2 Hierarchical Navigation

الخريطة تدعم التنقل داخل المستويات.

Level 1: Device Overview

يعرض الجهاز بالكامل:

- System Root
- Active Processes
- Main Services
- Network Activity
- Storage Activity
- Resource Utilization
- Important Events

Level 2: Process Topology

عند الدخول إلى Process معينة، يتم التركيز عليها وإظهار:

- Parent Process
- Child Processes
- Threads
- Loaded Modules
- Handles
- Memory Usage
- File Activity
- Network Activity
- Services
- Related System Events

Level 3: Resource Exploration

يمكن الدخول داخل كل مجموعة:

Network:

- Interfaces
- Sockets
- TCP Endpoints
- UDP Endpoints
- Connections
- Flows
- DNS Observations
- Packet Metadata

Storage:

- Files
- Directories
- File Handles
- Read Operations
- Write Operations
- File Changes

Memory:

- Working Set
- Private Bytes
- Commit
- Page Faults
- Memory Regions عند توفر مصدر موثوق.

Level 4: Detailed Investigation

يمكن الدخول إلى Connection أو File أو Socket أو Process Thread، وعرض علاقاته وأحداثه التاريخية.

4.3 Navigation Model

استخدام Breadcrumb:

Device > Processes > chrome.exe > Network > Connection > Packet Details

الرجوع للمستوى السابق لا يعيد بناء الخريطة من الصفر.

يجب الاحتفاظ بـ:

- Zoom
- Selected Node
- Filters
- View Configuration
- Navigation History

4.4 Node Design

كل Process Node تعرض المعلومات الأساسية:

- Application Icon
- Executable Name
- PID
- Process Instance ID
- CPU Usage
- Memory Usage
- Disk I/O
- Network I/O
- Connection Count
- Status

يجب أن تكون المعلومات مقروءة دون فتح تفاصيل إضافية.

يمكن للمستخدم اختيار كثافة المعلومات:

- Compact
- Standard
- Detailed

4.5 Relationship Types

Relationship| Visual Representation
Parent / Child| Solid directional line
Network Connection| Dashed line
File Access| Distinct dotted line
Service Dependency| Distinct colored line
Process Interaction| Directed relationship
Resource Consumption| Resource relationship
Temporal Correlation| Time-linked relationship

لا يجوز تفسير علاقة زمنية على أنها علاقة سببية دون دليل إضافي.

4.6 Layout Engines

دعم أكثر من طريقة لترتيب الخريطة:

- Hierarchical Layout
- Force-directed Layout
- Radial Layout
- Grouped Layout
- Focus Layout

يتم اختيار التخطيط المناسب تلقائيًا حسب نوع البيانات وحجم الخريطة، مع إمكانية تغييره يدويًا.

4.7 Graph Performance

يجب دعم:

- Lazy Expansion
- Node Clustering
- Virtualized Rendering
- Incremental Updates
- Edge Aggregation
- Search-based Focus
- Graph State Preservation

لا يجب تحميل جميع تفاصيل الجهاز في الرسم مرة واحدة.

---

5. Endpoint Telemetry Coverage

يهدف النظام إلى تغطية أكبر قدر عملي من نشاط الجهاز، مع توضيح ما يمكن رصده وما يحتاج صلاحيات أو مصادر إضافية.

5.1 Process Intelligence

تجميع:

- PID
- Process Instance ID
- Parent Process Instance ID
- Executable Name
- Executable Path
- Command Line
- Working Directory عند توفره
- Start Time
- Exit Time
- User Identity
- Session ID
- Integrity Level
- Architecture
- Image Hash
- Digital Signature
- Publisher
- Exit Status
- Process State

5.2 Process Execution Intelligence

تجميع:

- Process Creation
- Process Termination
- Parent-child Relationships
- Thread Creation and Termination
- Image Loading
- DLL Loading
- Handle Activity عند توفر مصدر مناسب
- Process Access
- Remote Thread Events عند توفرها
- Execution Metadata

5.3 CPU Intelligence

مراقبة:

- CPU Utilization
- CPU Time
- User Time
- Kernel Time
- Thread Count
- Context Switches
- CPU Usage History

5.4 Memory Intelligence

مراقبة:

- Working Set
- Private Bytes
- Peak Working Set
- Page Faults
- Commit Usage
- Paged Pool
- Nonpaged Pool
- Memory Allocation Events عند توفر مصدر مناسب

يجب توضيح الفرق بين الذاكرة الخاصة بالعملية والذاكرة المشتركة، وعدم جمع القيم بطريقة تؤدي إلى تضخيم استهلاك الجهاز.

5.5 Disk Intelligence

مراقبة:

- Read Operations
- Write Operations
- Read Bytes
- Write Bytes
- I/O Latency عند توفره
- Disk Queue Information
- File Access
- File Creation
- File Modification
- File Deletion
- Rename Operations

يجب الفصل بين Disk I/O المنسوب للعملية وبين نشاط القرص الكلي.

5.6 File Intelligence

تتبع:

- File Creation
- File Read
- File Write
- File Rename
- File Delete
- File Metadata Changes
- File Hash
- File Path
- File Size
- File Type
- Associated Process
- First Seen
- Last Modified

لا يعتبر اكتشاف تغير ملف وحده دليلًا على هوية العملية التي غيرته.

5.7 Registry Intelligence

تتبع:

- Registry Key Creation
- Registry Value Changes
- Registry Deletion
- Registry Access
- Associated Process
- Timestamp
- Previous and New Values عند إمكانية الحصول عليهما

يجب التعامل بحذر مع البيانات الحساسة الموجودة داخل Registry.

5.8 Network Intelligence

تتبع:

- Network Interfaces
- IPv4 / IPv6
- Local IP
- Remote IP
- Local Port
- Remote Port
- TCP
- UDP
- ICMP
- Listening Sockets
- Established Connections
- Connection Attempts
- Connection Failures
- Connection Closure
- DNS Queries
- DNS Responses
- Network Flows
- Bytes Sent
- Bytes Received

UDP لا يمتلك حالات اتصال مماثلة لـ TCP؛ لذلك يجب التعامل معه كنقاط نهاية وDatagrams وFlows حسب مصدر الرصد.

5.9 Socket Intelligence

تتبع:

- Socket Creation
- Bind
- Listen
- Accept
- Connect
- Send
- Receive
- Shutdown
- Close
- Local Endpoint
- Remote Endpoint
- Owning Process
- Protocol
- Timestamp

ليس كل Socket يمكن ربطه بعملية باستخدام Snapshot واحد، لذلك يجب دعم درجات مختلفة من Attribution.

5.10 Packet Intelligence

توفير Packet Metadata عند تفعيل Deep Inspection أو Forensic Capture:

- Packet Timestamp
- Direction
- Interface
- Source Address
- Destination Address
- Source Port
- Destination Port
- Transport Protocol
- Packet Length
- TCP Flags
- Fragment Information
- Capture Source
- Drop Information
- Flow Correlation

يمكن توفير Packet Capture عند الحاجة، لكن يجب مراعاة التكلفة التخزينية والخصوصية.

لا يعني تسجيل Packet Metadata إمكانية فك تشفير HTTPS أو قراءة المحتوى المشفر.

5.11 Services Intelligence

تتبع:

- Service Name
- Display Name
- Executable
- Service PID
- Start Type
- Service State
- Dependencies
- Associated Processes
- Start / Stop Events

5.12 System Intelligence

يشمل:

- Drivers
- Devices
- Users
- Logon Sessions
- Network Adapters
- System Configuration
- System Boot
- Shutdown
- Power Events
- Security Events

---

6. Windows Telemetry Architecture

لا يوجد مصدر Windows واحد يوفر جميع المعلومات المطلوبة.

يجب بناء Collector Architecture تجمع عدة مصادر وتوحد نتائجها.

6.1 ETW Collector

المسؤول عن:

- Process Events
- Thread Events
- CPU Events
- Disk I/O Events
- Kernel Events
- Selected Application Providers
- Real-time Event Consumption

يجب تسجيل:

- Lost Events
- Lost Buffers
- Provider Health
- Session Health
- Processing Latency

6.2 IP Helper Collector

استخدام Windows IP Helper APIs للحصول على:

- TCP Tables
- UDP Tables
- IPv4 / IPv6 Endpoints
- Owning PID
- TCP State

هذا المصدر يعتمد على Snapshots وإشعارات التغيير المتاحة، ولا يعوض وحده عن Event Stream كامل.

6.3 WFP Collector

استخدام Windows Filtering Platform للحصول على معلومات على مستوى:

- Application Layer Enforcement
- Connection Authorization
- Flow Establishment
- Endpoint Closure
- Selected Packet Layers
- Filtering Events

البدء باستخدام User-mode WFP Management APIs ومواضع الرصد المتاحة.

لا يتم تطوير Custom Kernel Callout Driver في MVP.

6.4 Packet Capture Adapter

توفير Adapter اختياري يعتمد على Windows Packet Monitor أو آلية Capture مناسبة.

وظائفه:

- Packet Capture
- Packet Filtering
- Packet Counting
- Drop Detection
- Flow Correlation

لا يتم تفعيل Packet Capture المستمر افتراضيًا.

6.5 Sysmon Adapter

يدعم استهلاك أحداث Sysmon عند وجوده.

لا يجب أن يكون Sysmon شرطًا لتشغيل المنتج.

يمكن استخدامه كمصدر إضافي للأحداث، مع احترام إعداداته وعدم تغييرها تلقائيًا.

6.6 Windows API Collectors

تستخدم APIs للحصول على:

- Process Metadata
- Memory Counters
- Handles
- Services
- Module Information
- Network Metadata

6.7 Source Attribution

كل Collector يسجل:

- Source ID
- Provider
- Collection Method
- Timestamp
- Confidence
- Known Limitations

لا يجوز إخفاء اختلاف مصادر البيانات أو دمج معلومات متعارضة دون تسجيل ذلك.

---

7. Unified Event Architecture

كل البيانات تدخل إلى Event Pipeline موحد.

7.1 Event Envelope

كل حدث يحتوي على:

- schema_version
- event_id
- event_type
- occurred_at
- observed_at
- ingested_at
- source_id
- provider
- host_id
- entity_type
- entity_id
- process_instance_id
- correlation_id
- causation_id
- attribution
- confidence
- is_estimated
- payload
- raw_evidence_reference

7.2 Event Processing Pipeline

Collector
→ Normalization
→ Validation
→ Deduplication
→ Enrichment
→ Correlation
→ Graph Update
→ Durable Event Storage
→ Analytics
→ UI Streaming

7.3 Event Reliability

- Collectors use bounded buffers.
- Event ingestion uses durable buffering.
- Processing supports at-least-once delivery.
- Storage deduplicates using stable Event IDs.
- Analytics exports are idempotent.
- UI supports reconnect and cursor replay.

يجب ألا يؤدي تعطل واجهة المستخدم إلى إيقاف Windows Service أو فقد الأحداث التي يستطيع الـ Service الاستمرار في جمعها.

7.4 Missing Data

عند وجود فجوة في التسجيل:

- تسجيل Telemetry Gap Event.
- تحديد المصدر المتأثر.
- تسجيل بداية ونهاية الفجوة إن أمكن.
- عرض تحذير للمستخدم.
- منع تقديم Timeline باعتباره كاملًا.

---

8. Unified Graph Data Model

8.1 Core Entities

- Host
- Process Instance
- Executable
- Thread
- Module
- Handle
- Memory Region
- File
- Registry Key
- Service
- Driver
- Device
- Network Interface
- Socket
- Connection
- Network Flow
- DNS Observation
- Packet Observation
- Event
- Detection
- Investigation
- Policy
- Evidence

8.2 Core Relationships

- CREATED_BY
- PARENT_OF
- CHILD_OF
- RUNS_AS
- LOADS_MODULE
- OWNS_HANDLE
- READS_FILE
- WRITES_FILE
- MODIFIES_REGISTRY
- BINDS_SOCKET
- LISTENS_ON
- CONNECTS_TO
- SENDS_TO
- RECEIVES_FROM
- USES_SERVICE
- DEPENDS_ON
- CONSUMES_RESOURCE
- OBSERVED_IN
- CORRELATED_WITH

8.3 Identity Management

PID وحده ليس هوية دائمة.

يجب إنشاء Process Instance ID فريد يربط العملية منذ إنشائها حتى انتهائها.

كل Child Process يرتبط بـ Parent Process Instance ID، وليس PID فقط.

يجب الاحتفاظ بمعرفات المصدر الأصلية، مثل Process GUID عندما يوفرها المصدر.

8.4 Temporal Relationships

كل Relationship يمكن أن تحتوي على:

- valid_from
- valid_to
- observed_at
- source_event_id
- confidence
- attribution_method

بهذا يمكن إعادة بناء شكل الخريطة في وقت سابق.

---

9. Storage Architecture

9.1 SQLite — Source of Truth

يستخدم لحفظ:

- Hosts
- Executables
- Process Instances
- Events
- Relationships
- Connections
- Sockets
- DNS Observations
- File Activities
- Services
- Detections
- Investigations
- Policies
- Evidence Metadata
- Collector State

9.2 DuckDB — Analytics

يستخدم في:

- Historical Aggregations
- Time-series Analysis
- Behavior Analysis
- Traffic Analytics
- Resource Trends
- Process Comparisons
- Investigation Queries

9.3 Parquet — Historical Analytics Storage

استخدام Parquet لحفظ مجموعات بيانات زمنية كبيرة ومقسمة حسب:

- Date
- Event Type
- Host
- Data Domain

9.4 Storage Policies

- Configurable Retention.
- Data Compression.
- Incremental Export.
- Data Integrity Checks.
- Recovery Procedures.
- Database Migrations.
- Storage Usage Monitoring.

يجب تجنب الكتابة المتزامنة غير المنضبطة إلى SQLite من DuckDB أو من أكثر من Writer.

الـ Analytics يجب أن تعمل على Snapshots أو ملفات Parquet أو اتصال قراءة مضبوط.

9.5 Storage Tiers

Standard:

- Process History
- Resource History
- Connection Metadata
- Important System Events

Deep:

- Detailed File Activity
- Extended Network Events
- Additional Process Telemetry

Forensic:

- Selected Packet Capture
- High-detail Activity
- Temporary Evidence Retention

---

10. Intelligence Engine

محرك التحليل مستقل عن Collectors وعن AI Provider.

10.1 Behavioral Baseline

إنشاء Baseline لكل Process وExecutable.

يتضمن:

- Normal Resource Usage
- Typical Child Processes
- Typical Network Destinations
- Typical Protocols
- Typical File Access
- Historical Execution Patterns

يجب مراعاة اختلاف السلوك حسب الوقت وسياق التشغيل والإصدار.

10.2 Correlation Engine

ربط الأحداث حسب:

- Process Instance ID
- Connection ID
- File ID
- Time Window
- Source Provider
- Relationship
- Session ID

10.3 Anomaly Detection

اكتشاف:

- Unusual Resource Usage
- Unexpected Network Connections
- Unusual Child Processes
- Abnormal File Activity
- Unexpected Service Changes
- Unusual Execution Patterns
- Unexpected Process Termination

10.4 Detection Model

كل Detection يحتوي على:

- Detection ID
- Rule ID
- Severity
- Confidence
- First Seen
- Last Seen
- Affected Entities
- Evidence IDs
- Explanation
- Recommended Investigation
- False Positive Feedback

Detection لا يعني تلقائيًا أن النشاط ضار.

10.5 Investigation Engine

يسمح للمستخدم بإنشاء تحقيق حول:

- Process
- Connection
- File
- Service
- Event
- Time Range
- Detection

ويجمع تلقائيًا الأحداث والعلاقات ذات الصلة.

10.6 Explainability

كل نتيجة تحليل يجب أن تجيب عن:

1. ماذا لاحظنا؟
2. متى حدث؟
3. ما الكيانات المرتبطة؟
4. ما الأدلة؟
5. ما مصدر كل دليل؟
6. ما درجة الثقة؟
7. ما البيانات غير المتاحة؟
8. ما التفسيرات البديلة؟

---

11. AI Architecture

11.1 AI Orchestrator

يتكون من:

- Intent Router
- Context Builder
- Evidence Retriever
- Local Model Adapter
- Cloud Model Adapter
- Tool Execution Layer
- Prompt Generator
- Privacy Filter
- Evidence Validator
- Response Generator
- Model Policy

11.2 Local AI

يدعم ربط النماذج المحلية من خلال Adapters قابلة للتبديل.

أمثلة التكامل:

- Ollama
- llama.cpp
- OpenAI-compatible Local APIs

لا يجب ربط المنتج بنموذج واحد.

11.3 Cloud AI

يدعم مزودي AI الخارجيين من خلال Provider Interface.

كل مزود يكون له:

- Authentication
- Model Selection
- Request Limits
- Privacy Policy
- Data Redaction
- Error Handling

11.4 Hybrid AI

التحليل الأساسي يتم محليًا.

يتم إرسال سياق محدد إلى Cloud AI فقط بموافقة المستخدم.

11.5 AI Assistant

يمكن للمستخدم طرح أسئلة مثل:

- لماذا ارتفع استهلاك الذاكرة؟
- ما العمليات التي أنشأها هذا التطبيق؟
- ما الاتصالات الخارجية المرتبطة بهذه العملية؟
- هل يوجد نشاط غير معتاد؟
- ماذا حدث قبل توقف التطبيق؟
- ما علاقة هذا الملف بهذه العملية؟

11.6 AI Evidence Rules

- كل Claim مهم يجب أن يحتوي على Evidence References.
- لا يجوز اختراع معلومات غير موجودة.
- يجب الفصل بين Observation وInference.
- يجب ذكر عدم توفر البيانات.
- يجب عدم تحويل Correlation إلى Causation.
- لا يملك AI صلاحيات مباشرة لتعديل النظام.

11.7 Prompt Generator

يسمح بإنشاء Prompts من:

- Selected Node
- Selected Relationship
- Investigation
- Event Range
- Entire Process History
- Network Activity
- File Activity
- Resource Behavior

كل Prompt يحتوي على:

- Context
- Evidence
- Time Range
- Question
- Expected Analysis Format
- Known Limitations

ويجب أن يكون قابلًا للنسخ والتصدير.

11.8 AI Tool Permissions

أدوات القراءة المسموح بها:

- get_process_details
- get_process_tree
- get_process_connections
- get_process_file_activity
- get_dns_history
- get_socket_details
- get_flow_statistics
- search_events
- get_process_timeline
- investigate_entity
- compare_process_behavior
- get_system_resource_history

أي Tool تحكمية تحتاج صلاحيات وموافقة مستقلة.

---

12. Control & Policy Engine

التحكم ميزة اختيارية، وليس أساس التشغيل.

12.1 Capabilities

- Block Network Connection
- Allow Network Connection
- Create Application Policy
- Pause or Resume Supported Monitoring
- Terminate Process
- Manage Selected Policies

12.2 Approval Requirements

تحتاج الإجراءات التالية إلى موافقة صريحة:

- Terminating Processes
- Changing Firewall Rules
- Installing or Removing Privileged Services
- Deleting Historical Data
- Destructive Retention Changes
- Sending Telemetry to Cloud
- Security Configuration Changes

12.3 Safety

- Least Privilege.
- Explicit Confirmation.
- Audit Trail.
- Policy Versioning.
- Rollback Where Possible.
- Recovery Mode.
- No Arbitrary Shell Execution.
- No Automatic Blocking Based Only on AI Opinion.

---

13. Application Architecture

13.1 Technology Stack

Desktop:

- Tauri 2
- React
- TypeScript
- Vite

Native:

- Rust
- Windows APIs
- ETW
- IP Helper
- WFP

Background:

- Independent Windows Service

IPC:

- Windows Named Pipes
- Protocol Buffers
- Explicit ACLs
- Authenticated Requests
- Authorization Per Operation

Storage:

- SQLite
- DuckDB
- Parquet

13.2 Architecture Overview

React UI
↕
Tauri Host
↕
Secure IPC
↕
Windows Service
↕
Telemetry Collectors
↕
Event Ingestion
↕
Normalization & Correlation
↕
Graph Engine
↕
SQLite Event Store
↕
Analytics / Intelligence / AI

13.3 Service Design

الـ Windows Service يجب أن يعمل مستقلًا عن واجهة التطبيق.

في حالة إغلاق Desktop:

- يستمر الجمع حسب إعدادات المستخدم.
- تستمر كتابة الأحداث.
- تستمر مراقبة صحة الـ Collectors.
- يمكن فتح التطبيق مجددًا واسترجاع الخريطة والتاريخ.

لا يتم استخدام LocalSystem تلقائيًا إذا كانت هوية خدمة أقل صلاحية كافية.

13.4 IPC Security

- Restrictive Named Pipe ACL.
- Client Authentication.
- Request Authorization.
- Input Validation.
- Rate Limiting.
- Protocol Versioning.
- Audit Logging.

13.5 Frontend Rendering

- Graph Rendering Layer.
- Node Components.
- Edge Components.
- Graph State Manager.
- Timeline Renderer.
- Data Query Layer.
- Real-time Update Stream.

يجب فصل بيانات الرسم عن بيانات المصدر الخام.

---

14. Repository Structure

Monorepo باستخدام Cargo Workspace وnpm/pnpm Workspace.

endpoint-intelligence/
│
├── apps/
│   ├── desktop/
│   │   ├── src/
│   │   └── src-tauri/
│   └── service-installer/
│
├── crates/
│   ├── common/
│   ├── agent-runtime/
│   ├── windows-service/
│   ├── configuration/
│   ├── telemetry/
│   ├── telemetry-etw/
│   ├── telemetry-iphelper/
│   ├── telemetry-wfp/
│   ├── telemetry-packet/
│   ├── telemetry-sysmon/
│   ├── process-intelligence/
│   ├── network-intelligence/
│   ├── file-intelligence/
│   ├── system-intelligence/
│   ├── event-ingestion/
│   ├── event-normalizer/
│   ├── correlation-engine/
│   ├── graph-engine/
│   ├── storage-sqlite/
│   ├── analytics-duckdb/
│   ├── detection-engine/
│   ├── investigation-engine/
│   ├── ai-orchestrator/
│   ├── control-engine/
│   └── ipc-server/
│
├── contracts/
│   ├── protobuf/
│   ├── events/
│   └── json-schema/
│
├── database/
│   ├── migrations/
│   └── analytics/
│
├── ai/
│   ├── prompts/
│   ├── tools/
│   ├── policies/
│   └── evaluations/
│
├── infrastructure/
│   ├── packaging/
│   ├── signing/
│   ├── installer/
│   └── update/
│
├── tests/
│   ├── unit/
│   ├── integration/
│   ├── e2e/
│   ├── performance/
│   ├── security/
│   └── fixtures/
│
└── docs/
    ├── architecture/
    ├── adr/
    ├── api/
    ├── events/
    ├── security/
    └── development/

---

15. Main Application Views

رغم اعتماد Workspace واحدة، هناك مناظير متعددة للخريطة.

15.1 Device Overview

- Device Health
- Process Topology
- Resource Overview
- Network Activity
- Important Events

15.2 Process Topology

- Process Tree
- Process Relationships
- Resource Metrics
- Network and File Relationships

15.3 Network View

- Network Interfaces
- Sockets
- Connections
- Protocols
- Flows
- DNS
- Packet Metadata

15.4 File View

- File Relationships
- File Activity
- Read/Write History
- Process Attribution

15.5 Resource View

- CPU
- Memory
- Disk
- Network
- Historical Trends

15.6 Timeline View

- All Events
- Entity-specific History
- Event Correlation
- Playback
- Historical Graph Reconstruction

15.7 Investigation View

- Investigation Context
- Related Entities
- Evidence
- Detection Results
- AI Explanation

15.8 AI View

- Natural Language Questions
- Generated Prompts
- Local AI
- Cloud AI
- Hybrid AI

---

16. Data Collection Profiles

يجب توفير ثلاثة Profiles رئيسية.

Standard Monitoring

مناسب للاستخدام اليومي:

- Process Lifecycle
- CPU and Memory Metrics
- Basic Disk I/O
- Network Endpoint Metadata
- Important System Events
- Basic File Events

Deep Inspection

للاستكشاف التفصيلي:

- Detailed Process Activity
- Extended File Events
- Socket Events
- Flow Statistics
- Additional Network Telemetry
- Extended Resource History

Forensic Capture

لتحقيق محدد:

- High-detail Event Capture
- Selected Packet Capture
- Detailed Timeline
- Evidence Preservation
- Investigation Snapshot

كل Profile له تكلفة موارد وتخزين واضحة، ويمكن تخصيصه حسب الحاجة.

---

17. Performance Requirements

الأرقام التالية أهداف أولية يجب قياسها على أجهزة مرجعية، وليست ضمانات.

Metric| Initial Target
Normal Monitoring CPU| أقل من 3%
Agent RAM| أقل من 200 MB
UI Event Latency| أقل من ثانية
Event Loss| مقاس ومعلن
UI Responsiveness| دون تجمد تحت الحمل
Storage Growth| قابل للضبط حسب Profile

اختبار الأحمال:

- 100 Events/sec
- 1,000 Events/sec
- 5,000 Events/sec

يجب قياس:

- CPU
- RAM
- Disk Writes
- Event Latency
- Buffer Pressure
- Event Loss
- Graph Rendering Performance

---

18. Security Requirements

- Least Privilege.
- Secure IPC.
- Service Hardening.
- Explicit Authorization.
- Safe Update Mechanism.
- Signed Release Artifacts.
- Secure Configuration Storage.
- Audit Logging.
- Data Retention Controls.
- Local-first Privacy.
- Cloud Consent.
- No Arbitrary Command Execution.
- No Silent Firewall Changes.

أي تجربة تتطلب تغيير إعدادات Firewall أو تثبيت خدمة بصلاحيات مرتفعة تتم داخل Windows VM معزولة، وليس على جهاز التطوير دون موافقة.

---

19. Testing Strategy

19.1 Unit Tests

- Event Normalization
- Process Identity
- Graph Relationships
- Correlation
- Storage
- Detection Rules
- Prompt Generation

19.2 Integration Tests

- ETW Collection
- IP Helper Snapshots
- WFP Events
- Sysmon Adapter
- SQLite
- DuckDB
- IPC
- Service Lifecycle

19.3 End-to-End Tests

- Process Creation
- Process Termination
- PID Reuse
- Parent-child Relationships
- Network Attribution
- Short-lived Connections
- UDP Activity
- File Attribution
- Event Replay
- AI Investigation

19.4 Reliability Tests

- ETW Buffer Loss
- Collector Restart
- Service Crash and Recovery
- UI Crash While Service Continues
- SQLite Recovery
- Interrupted Writes
- Large Event Backlog
- Storage Exhaustion
- Network Capture Overload

19.5 Security Tests

- IPC Unauthorized Access
- Privilege Escalation Boundaries
- Invalid Requests
- Policy Rollback
- Data Exfiltration Boundaries
- AI Tool Permissions
- Cloud Privacy Controls

19.6 Platform Requirement

اختبارات Windows APIs يجب أن تنفذ على Windows حقيقي.

WSL مفيد للتطوير وبعض الاختبارات العامة، لكنه لا يثبت صحة ETW أو WFP أو Windows Service.

---

20. Engineering Execution Roadmap

يتم ترتيب العمل حسب الاعتماديات الهندسية، وليس حسب تقسيم زمني اعتباطي.

Workstream A — Repository & Governance

- Repository Assessment
- Architecture Baseline
- Engineering Standards
- Contracts
- Testing Strategy
- Security Requirements

Workstream B — Domain Foundation

- Core Entities
- Process Identity
- Event Envelope
- Relationship Model
- Database Schema
- IPC Contracts

Workstream C — Windows Service

- Service Runtime
- Service Identity
- Configuration
- Lifecycle
- Logging
- Health Monitoring
- Secure IPC

Workstream D — Telemetry

- Process Collector
- ETW Collector
- IP Helper Collector
- WFP Collector
- File Telemetry
- System Services
- Sysmon Adapter
- Packet Adapter

Workstream E — Event Processing

- Ingestion
- Normalization
- Validation
- Deduplication
- Enrichment
- Correlation
- Persistence
- Event Replay

Workstream F — Process Intelligence

- Process Lifecycle
- Process Metadata
- Process Relationships
- Resource Metrics
- Process History
- Process Behavior

Workstream G — Network Intelligence

- Interfaces
- Sockets
- TCP / UDP
- DNS
- Connections
- Flows
- Packet Metadata
- Process Attribution

Workstream H — File & System Intelligence

- File Activity
- Registry Activity
- Services
- Drivers
- Devices
- System Events

Workstream I — Historical Intelligence

- Event Timeline
- Temporal Graph
- Historical Snapshots
- Replay
- Investigation History

Workstream J — Graph Intelligence

- Graph Model
- Layout Engine
- Incremental Updates
- Hierarchical Navigation
- Lazy Expansion
- Graph Search
- Visual Filtering

Workstream K — Analytics & Detection

- Behavioral Baseline
- Anomaly Detection
- Correlation Rules
- Detection Engine
- Investigation Engine
- Evidence Model

Workstream L — AI Integration

- AI Orchestrator
- Local Provider
- Cloud Provider
- Context Builder
- Prompt Generator
- Evidence Validation
- AI Tools
- Privacy Policies

Workstream M — Control & Policy

- Policy Model
- WFP Management
- Approval Workflow
- Audit Trail
- Rollback
- Recovery

Workstream N — Desktop Experience

- Ribbon
- Topology Workspace
- Timeline
- Node Details
- Search
- Filters
- Theme Synchronization
- AI Assistant

Workstream O — Release

- Installer
- Service Installation
- Code Signing
- Updates
- Diagnostics
- Documentation
- Release Validation

يمكن تنفيذ بعض الأعمال بالتوازي عندما تكون العقود مستقرة، لكن لا يجوز البدء في تكاملات تعتمد على عقود لم يتم اعتمادها.

---

21. Engineering Governance

يجب إنشاء الوثائق التالية والحفاظ عليها:

- PROJECT_CHARTER.md
- ARCHITECTURE_BASELINE.md
- IMPLEMENTATION_BACKLOG.md
- DEPENDENCY_GRAPH.md
- MODULE_REGISTRY.md
- CONTRACT_REGISTRY.md
- TEST_STRATEGY.md
- SECURITY_REQUIREMENTS.md
- QUALITY_GATES.md
- EXECUTION_STATE.md
- EXECUTION_LOG.md
- KNOWN_ISSUES.md
- TECHNICAL_DEBT.md
- RELEASE_READINESS.md

Task State Machine

Pending → Ready → In Progress → Testing → Verified

حالات إضافية:

- Blocked
- Failed
- Needs Review
- Deferred
- Rejected

كل Task يجب أن تحتوي على:

- ID
- Title
- Domain
- Priority
- Dependencies
- Description
- Deliverables
- Acceptance Criteria
- Quality Gates
- Risk
- Requires Windows
- Requires Admin

Execution Loop

1. Read Current State.
2. Inspect Repository.
3. Select a Ready Task.
4. Read Relevant Contracts.
5. Inspect Existing Implementation.
6. Design the Smallest Correct Change.
7. Implement.
8. Run Targeted Tests.
9. Run Regression Tests.
10. Review Security and Performance.
11. Update Documentation.
12. Update Execution State.
13. Commit Verified Changes.
14. Select the Next Ready Task.

Parallel Agents

عند استخدام عدة Agents:

- لكل Agent ملكية ملفات واضحة.
- العقود مشتركة ومعتمدة.
- يوجد Integration Owner.
- كل تغيير يمر بالاختبارات.
- لا يسمح بتعديلات متزامنة غير منسقة على نفس الملفات.

---

22. Quality Gates

لا تعتبر أي ميزة مكتملة لمجرد أن الكود يعمل أو أن المشروع تم بناؤه بنجاح.

كل وحدة يجب أن تمر بـ:

- Formatting
- Compilation
- Clippy
- ESLint
- TypeScript Typecheck
- Unit Tests
- Contract Tests
- Integration Tests
- Regression Tests
- Security Review
- Performance Measurement
- Documentation Review

يجب عدم:

- استخدام Placeholders في Production Paths.
- إخفاء الأخطاء بإرجاع نتائج فارغة.
- تخطي الاختبارات الفاشلة.
- الادعاء بنجاح اختبار لم يتم تشغيله.
- الادعاء باكتمال Feature لم يتم التحقق منها.

---

23. Acceptance Criteria

يعتبر المنتج قد حقق رؤيته الأساسية عندما يستطيع المستخدم:

1. رؤية العمليات الموجودة على الجهاز في خريطة رسومية حية.
2. فهم العلاقات بين Parent وChild Processes.
3. رؤية PID وProcess Identity والموارد الأساسية لكل Process.
4. استكشاف استهلاك CPU وMemory وDisk وNetwork.
5. رؤية الاتصالات والـ Sockets والـ Protocols.
6. الانتقال من Process إلى Connection أو File أو Service.
7. استكشاف تفاصيل الكيانات داخل الخريطة نفسها.
8. مشاهدة الأحداث لحظيًا.
9. الرجوع إلى تاريخ نشاط الجهاز.
10. إعادة بناء العلاقات في وقت سابق.
11. معرفة مصدر كل حدث ودرجة موثوقية إسناده.
12. تشغيل Behavioral Analysis.
13. إنشاء Investigations مرتبطة بأدلة.
14. توليد Prompts من سياق محدد.
15. استخدام Local AI أو Cloud AI بموافقة المستخدم.
16. استمرار خدمة جمع البيانات عند إغلاق واجهة التطبيق.
17. معرفة أي فجوات أو قيود في جمع البيانات.

---

24. Known Technical Limitations

يجب التعامل مع القيود التالية كجزء من التصميم وليس كأخطاء يجب إخفاؤها:

- PID قد يعاد استخدامه؛ Process Instance Identity ضرورية.
- ETW يمكن أن يفقد أحداثًا تحت الضغط.
- IP Helper يوفر Snapshots، وليس سجلًا كاملًا لكل تغير.
- UDP لا يمتلك TCP Connection State مماثلًا.
- ليس كل Packet يمكن إسنادها بدقة إلى Process.
- Network Counters لا تعني دائمًا Traffic Attribution دقيقًا لكل Process.
- USN Journal لا يثبت وحده العملية التي عدلت الملف.
- File Attribution يحتاج مصادر إضافية وربطًا زمنيًا.
- HTTPS Packet Capture لا يعني قراءة المحتوى المشفر.
- Memory Snapshots لا تعني إمكانية مراقبة كل Memory Operation دون تكلفة.
- بعض البيانات تتطلب صلاحيات مرتفعة أو مصادر إضافية.
- Packet-level Monitoring المستمر قد يستهلك مساحة وموارد كبيرة.

عند غياب البيانات، يجب إظهار Unknown أو Not Available أو Estimated، بدلًا من اختراع قيمة.

---

25. Human Approval Boundaries

يجب طلب موافقة صريحة قبل:

- تثبيت أو تحديث أو إزالة Windows Service بصلاحيات مرتفعة على جهاز التطوير.
- تغيير Firewall أو WFP Rules.
- إيقاف Process.
- حذف تاريخ الأحداث.
- تغيير Retention بشكل مدمر.
- إرسال Telemetry إلى Cloud.
- تنفيذ Database Migration مدمرة.
- تعديل إعدادات أمان Windows.

الاختبارات ذات الصلاحيات المرتفعة تفضل أن تنفذ داخل Windows VM معزولة.

---

26. Final Product Definition

Endpoint Intelligence هو نظام محلي متكامل لبناء خريطة حية وتاريخية للجهاز، يربط كل ما يمكن رصده من عمليات وموارد وملفات وخدمات واتصالات وأحداث في نموذج واحد قابل للاستكشاف والتحليل.

المستخدم لا يرى مجرد بيانات منفصلة، بل يستطيع تتبع سلوك أي Process وفهم علاقتها بباقي النظام، والرجوع إلى تاريخ نشاطها، وتحليل الأحداث والأدلة باستخدام Intelligence Engine وAI Providers.

The Product in One Sentence:

A visual, process-centric intelligence platform that continuously observes, correlates, remembers, and explains everything happening across a Windows endpoint.

---

27. Final Engineering Directive

Take ownership of the entire engineering execution.

Continuously deliver small, integrated, tested changes.

Do not stop after scaffolding or documentation.

Do not stop after the first prototype.

Do not replace missing implementation with mock data or placeholder functionality.

Do not claim complete coverage where the Windows telemetry source does not provide it.

Keep the Graph, Event Store, and Intelligence Engine as the central architectural foundations.

Continue until all approved requirements are implemented and verified, or until a documented external blocker requires human intervention.

Every completed work unit must report:

- Implemented Functionality
- Files Changed
- Contract Changes
- Tests Executed
- Actual Test Results
- Performance Measurements
- Security Considerations
- Known Limitations
- Blockers
- Next Ready Tasks

The ultimate goal is not to build another system monitor. It is to build a visual intelligence layer that makes the behavior of an entire Windows endpoint understandable, searchable, explainable, and historically traceable.

---

## Graph-First UX Supersession Note (2026-12-14)

The comprehensive plan above remains the governing source of truth for
product scope, architecture, collectors, security, and engineering
rules, and is preserved verbatim. One part is superseded: the
dashboard-oriented visual contract (ribbon workspace, permanent
details/inspector panel, table-first views, persistent AI/timeline
panels, and the mockups in `docs/mockups/`, now historical references
only).

The active UX contract is the graph-first redesign approved by
Abdullah on 2026-12-14: one graph, one focused entity, direct
relationships, progressive exploration, one Back button. It is
specified in `docs/UX_DESIGN_SPEC.md`,
`docs/GRAPH_NAVIGATION_MODEL.md`, and
`docs/GRAPH_ENTITY_VISUAL_MAPPING.md`, implemented on branch
`feature/graph-first-ux` (Tasks A–L: UX contract, typed graph
contracts, `graph_neighborhood` backend, navigation state machine,
generic graph canvas, process/network/file/service graphs, timeline
and AI as contextual tools, legacy UI cleanup, verification). Where
the plan above describes the old workspace layout, the graph-first
specs win; everywhere else the plan above still governs. No merge to
`main` without Abdullah's visual approval.
