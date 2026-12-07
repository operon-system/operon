# Hỏi & Đáp (Q&A): Workspace, Phạm Vi Micro-App & Nguyên Lý Xuyên Suốt

Tài liệu giải đáp nhanh cho người mới về **Workspace** trong Operon: Workspace quản lý gì, ảnh hưởng đến từng micro-app ra sao, cái gì dùng chung toàn máy, và 7 nguyên lý kiến trúc xuyên suốt hệ thống.

---

## Tổng Quan Phạm Vi (Visual Map)

```mermaid
flowchart TB
  SSOT["SQLite SSOT (~/.operon/data/operon.sqlite)<br/>workspaces + system_settings.active_workspace_id"]
  DMN["Local Daemon Gateway (127.0.0.1:8765) + SSE Hub"]
  KRN["Host Shell & @operon/kernel (kernel.workspace.activeId)"]

  SSOT <--> DMN
  DMN <-->|"Switch API + SSE workspace_switched"| KRN

  subgraph WS_SCOPED["Theo Workspace (Workspace-Scoped)"]
    BRW["@operon/browsers<br/>Profiles · Proxy Pool · Trash · Live SSE"]
    TSK["@operon/tasks<br/>Tasks · Browser Link"]
    CHT["@operon/chat<br/>AI Tools (list_browser_profiles, list_tasks)"]
    WSP["@operon/workspaces<br/>CRUD · Switch · Exact-Slug Delete"]
  end

  subgraph GLOBAL_SCOPED["Dùng Chung Toàn Máy (Machine-Global)"]
    DRV["Browsers -> Tab Drivers<br/>~/.operon/browser/runtimes"]
    ACT["@operon/actions<br/>Local CI Runner & Logs"]
    SYS["@operon/system<br/>Secrets · Daemon Settings · Diagnostics"]
    SES["Running Browser Sessions<br/>Tiếp tục chạy nền khi đổi workspace"]
  end

  KRN -->|"Tự động lọc & refetch theo activeWorkspaceId"| WS_SCOPED
  KRN -. "Không bị lọc/reset khi đổi workspace" .-> GLOBAL_SCOPED
```

---

## Phần 1 — Khái Niệm & Vòng Đời Workspace

### Q1. Workspace trong Operon là gì? Có giới hạn hay tính phí không?
**Workspace** là không gian làm việc dùng để tách nhóm tài nguyên vận hành (`browser profile`, `proxy pool`, `task`, lịch sử hoạt động trình duyệt) ngay trên máy của bạn theo dự án, team hoặc khách hàng.

- **100% miễn phí & offline-first:** Không có gói `Free`/`Pro`/`Enterprise`, không giới hạn số lượng workspace, không bắt buộc đăng nhập Cloud.
- **Workspace mặc định:** Hệ thống luôn khởi tạo sẵn `'local-default'` trong SQLite. Mọi dữ liệu mồ côi khi nâng cấp đều được tự động gán về một workspace hợp lệ.

---

### Q2. Dữ liệu Workspace lưu ở đâu? Giao diện Web/Desktop và CLI `opn` có nhìn thấy cùng trạng thái không?
**Có.** Cả Host Shell, các micro-app và `opn workspace` CLI đều đọc/ghi về **một nguồn sự thật duy nhất (SSOT)**:
- **File database:** `~/.operon/data/operon.sqlite` (bảng `workspaces` và khóa `active_workspace_id` trong `system_settings`).
- **Luồng đồng bộ 2 chiều:** Khi bạn chuyển workspace ở `CommandCenter`, `TitlebarMenubar`, `/workspaces` hay qua Chat `/workspaces`, UI gọi `POST /api/v1/system/workspaces/switch`. Local `daemon` ghi SQLite rồi phát sự kiện SSE `workspace_switched`; tất cả tab/view đang mở cập nhật `kernel.workspace.activeId` và bắn sự kiện `opn:workspace-changed`.
- **Khi `daemon` tắt:**
  - `opn workspace` CLI vẫn đọc/ghi trực tiếp được xuống `operon.sqlite`.
  - Console UI chuyển sang chế độ fallback **chỉ đọc `'local-default'`** và khóa các thao tác tạo/sửa/xóa để tránh sinh dữ liệu lệch với DB gốc.
  - Dữ liệu legacy cũ từng nằm trong `localStorage` (`operon:local-workspaces`) được chuyển một lần sang SQLite qua `POST /api/v1/system/workspaces/migrate`.

---

### Q3. Khi chuyển sang Workspace khác, chuyện gì xảy ra với trình duyệt đang mở?
- **UI & Danh sách:** Mọi sheet/drawer chi tiết của workspace cũ tự đóng lại để tránh sửa nhầm bản ghi; bảng `Profiles`, `Proxies`, `Trash`, `Tasks` và panel `Live SSE Stream` tải lại dữ liệu của workspace mới.
- **Phiên trình duyệt đang chạy nền (`browser sessions`):** **Không bị tắt.** Trình duyệt đã bật ở Workspace A tiếp tục chạy độc lập dưới quản lý của `daemon`. Trong `@operon/browsers`, bộ lọc mặc định (`scope = 'workspace'`) chỉ hiển thị các profile và session thuộc workspace đang chọn (có thể đổi sang xem tất cả nếu chuyển bộ lọc).

---

### Q4. Vì sao có lúc không xóa được Workspace? Xóa Workspace sẽ xóa những gì?
Cơ chế xóa được bảo vệ chặt ở cả `daemon` và CLI (`opn workspace delete`):
1. **3 trường hợp luôn bị chặn:**
   - Không thể xóa `'local-default'`.
   - Không thể xóa workspace **cuối cùng** còn lại trên máy.
   - Không thể xóa khi workspace đó vẫn còn `browser session` đang chạy (`409 Conflict` — phải đóng trình duyệt trước).
2. **Xác nhận an toàn:** Trên UI phải gõ đúng `slug` của workspace; trên CLI phải truyền cờ `--yes`.
3. **Phạm vi dọn dẹp nguyên tử khi xóa thành công:** Xóa toàn bộ `browsers`, `proxies`, `tasks`, `browser_activity_logs` thuộc workspace đó trong SQLite, xóa thư mục profile `prf_*` trên đĩa và xóa khóa `default_profile` của workspace đó. Nếu workspace vừa xóa đang active, hệ thống tự chuyển active về `'local-default'` (hoặc workspace hợp lệ kế tiếp).

---

## Phần 2 — Phạm Vi Workspace Đối Với Toàn Bộ Micro-App

### Bảng tóm tắt nhanh

| Module / Micro-App | Đường dẫn | Phạm vi | Hành vi cụ thể khi đổi `activeWorkspaceId` |
| :--- | :--- | :--- | :--- |
| **`@operon/browsers`** — Profiles, Proxies, Trash, Live SSE | `/browsers/index` | **Theo Workspace** | Tự refetch danh sách profile (mặc định `scope='workspace'`), proxy pool, trash, bộ đếm KPI và lọc `Live SSE Stream` + `Active Sessions`. Tạo mới, CSV import và `autoDetect` gắn thẳng vào `activeWorkspaceId`. |
| **`@operon/browsers`** — Tab Drivers | `/browsers/index` | **Toàn máy (Global)** | Chia sẻ chung thư mục Chromium tại `~/.operon/browser/runtimes/`. Đổi workspace không ảnh hưởng driver đã cài. |
| **`@operon/tasks`** | `/tasks/index` | **Theo Workspace** | Tự tải lại bảng `tasks` và danh sách `browser profile` có thể gắn cho workspace mới; task mới tạo tự gắn `workspace_id = activeWorkspaceId`. |
| **`@operon/chat`** | `/chat` | **Tool theo Workspace** | Empty state hiện tên workspace đang mở. Hai tool AI `list_browser_profiles` và `list_tasks` tự lọc đúng `kernel.workspace.activeId`. Lệnh `/workspaces` và tool `manage_workspaces` đổi được workspace ngay trong hội thoại. |
| **`@operon/workspaces`** | `/workspaces`, `/workspaces/:id` | **Quản trị Workspace** | Liệt kê tất cả workspace trên máy (`Active`, `Archived`, `Current Active`), tạo/chỉnh sửa/chuyển đổi/xóa, hiển thị lệnh `opn workspace switch <slug>`. |
| **`@operon/actions`** | `/actions/runs` | **Toàn máy (Global)** | Chạy và xem log Local CI (`/system/ci-logs`, `/ci-run`, `/processes`) cho mã nguồn cục bộ; không chia theo workspace. |
| **`@operon/system`** | `/system/*` | **Toàn máy (Global)** | Quản lý cài đặt daemon, `SecretStore` (`~/.operon/system/secrets.json`), diagnostics thiết bị. Hiển thị `Current Workspace ID` ở phần thông tin ngữ cảnh; các tab Phase 1 placeholder (Users/Roles/Audit) chưa kích hoạt phân quyền đa user. |
| **`apps/shell` Core & Analytics** | Workbench Chrome, `/dashboard/analytics` | **Điều phối & Tổng hợp** | `TitlebarMenubar`, `CommandCenter`, `StatusBar`, `WorkbenchSettingsDialog` gắn trực tiếp với `useWorkspaceStore`. Trang Analytics đọc tổng số Workspace (`Total` / `Active`), Plugins và trạng thái `daemon`. |

### Q5. Tôi có thể chuyển một Browser Profile từ Workspace này sang Workspace khác không?
**Có.** Trong **Browser Detail Inspector** của `@operon/browsers`, khi có từ 2 workspace trở lên sẽ xuất hiện hành động **Move to workspace**:
- Cập nhật `workspace_id` của profile trong SQLite.
- Nếu profile đó đang có `task` gắn kèm (`browser_id`), dữ liệu liên kết giữa `tasks` và `browsers` được đồng bộ sang workspace đích để không bị gãy tham chiếu.
- Cập nhật lại cấu hình `default_profile` theo từng workspace.

### Q6. Tại sao `Drivers`, `Secrets` và `Actions` không chia riêng theo từng Workspace?
Vì đây là tài nguyên **cấp thiết bị (device/machine level)**:
- **Browser Drivers (`~/.operon/browser/runtimes/`):** Bộ nhị phân Chromium nặng hàng trăm MB; mọi workspace dùng chung bộ driver của máy thay vì tải lặp nhiều bản.
- **Secret Store (`~/.operon/system/secrets.json`):** Khóa mã hóa `.secret_key` gắn với máy cục bộ để các luồng/runner tra cứu tập trung theo tên secret.
- **Actions (`/actions/runs`):** Theo dõi tiến trình lệnh build/test (`cargo`, `pnpm`, local CI) của workspace mã nguồn trên máy chứ không phải chiến dịch trình duyệt.

### Q7. Nếu tôi quên mình đang ở Workspace nào hoặc muốn thao tác nhanh từ Terminal thì sao?
- **Trên giao diện:** Nhìn thanh trên cùng (**Command Center** ở giữa titlebar hoặc menu **Workspace** góc trái) và **Status Bar** ở cạnh dưới.
- **Từ Terminal (`opn` CLI):**
  ```bash
  opn workspace list                    # Xem tất cả workspace (* đánh dấu workspace đang active)
  opn workspace current                 # Xem workspace đang active hiện tại
  opn workspace create "Tên dự án"      # Tạo workspace mới
  opn workspace switch <slug-hoặc-id>   # Đổi active workspace (UI tự đồng bộ qua SSE/fetch)
  opn workspace delete <slug> --yes     # Xóa an toàn workspace không còn session chạy
  ```

---

## Phần 3 — 7 Nguyên Lý Xuyên Suốt Cần Nắm

### Nguyên lý 1 — Tách biệt vòng đời Daemon và UI (Invariants P1 & P2)
Trên một máy chỉ có **duy nhất 1 local `daemon`** chạy tại `127.0.0.1:8765`. Web Console, Desktop Tauri app hay CLI chỉ là các "khách" kết nối vào daemon đó. Đóng trình duyệt giao diện hay reload UI **không bao giờ** giết daemon hoặc tắt các phiên trình duyệt tự động đang chạy nền.

### Nguyên lý 2 — Một gốc lưu trữ, một nguồn sự thật (SSOT — Invariants S1 & Z2)
Toàn bộ dữ liệu cục bộ nằm gọn dưới `~/.operon/` (`bin/`, `apps/desk/`, `browser/`, `data/`, `logs/`, `system/`). Không tách hai database riêng cho UI và CLI: mọi công cụ đều nói chuyện qua cùng API `:8765` và cùng file `operon.sqlite`.

### Nguyên lý 3 — Host Shell & Kernel làm lớp trung gian, Micro-App không ôm state toàn cục
`apps/shell` + `@operon/kernel` giữ quyền sở hữu `activeWorkspaceId`, auth cục bộ (`local_operator`), danh sách task nền và luồng SSE. Micro-app (`browsers`, `tasks`, `chat`, `actions`...) chỉ nhận ngữ cảnh qua `kernel.workspace` — nhờ đó Core và từng micro-app tách rời ranh giới phụ thuộc và test độc lập được.

### Nguyên lý 4 — Cô lập hoàn toàn từng Browser Profile (Invariant M2)
Dù dùng chung máy và có thể chạy song song giữa nhiều workspace, mỗi `browser profile` (`prf_*`) đều có thư mục dữ liệu riêng (`user-data-dir`), hạt giống fingerprint PRNG riêng, bộ cookie riêng và cổng CDP riêng. Hai profile không thể rò rỉ session sang nhau.

### Nguyên lý 5 — Fail-Fast, không shim che giấu lỗi (Invariant S2)
Hệ thống từ chối các lớp vá chéo kiểu "đọc tạm `localStorage` rồi âm thầm ghi đè SQLite" hoặc tự đoán giá trị mặc định khi thiếu biến môi trường bắt buộc. Khi `daemon` tắt hoặc thiếu cấu hình, hệ thống báo rõ và chuyển sang chỉ đọc an toàn.

### Nguyên lý 6 — Dữ liệu nhạy cảm luôn mã hóa tại chỗ & che khi trả ra (Invariant Z1)
Secret (`~/.operon/system/secrets.json`) được mã hóa **AES-256-GCM** trước khi ghi đĩa, đồng bộ ghi bằng mutex + ghi tạm rồi đổi tên file. Endpoint danh sách credential và proxy chỉ trả về metadata/tên đã che, không trả mật khẩu plaintext ra UI hay log.

### Nguyên lý 7 — Offline-First trọn vẹn, mở sẵn Port cho tương lai (Invariant D1)
Toàn bộ lõi vận hành (`daemon`, `browser`, `secret`, `workspace`) chạy hoàn toàn trên máy mà không cần kết nối mạng hay dịch vụ ngoài. Các cổng đồng bộ như `ProfileSyncPort` (mặc định `NoopProfileSync` trong Rust) và `KernelAuthContext` được giữ dưới dạng interface sạch để nếu mở rộng đồng bộ từ xa sau này thì Core vẫn không thay đổi logic nền.
