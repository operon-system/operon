# Hướng dẫn Release hàng ngày

Operon phát hành **2 phần độc lập** (sửa phần nào thì release phần đó, hoặc release cả 2):

| Bạn vừa sửa gì? | Phát hành bằng tag nào? | Đầu ra cho người dùng |
| :--- | :--- | :--- |
| **Rust / CLI / Gateway** (`crates/`, `opn.exe`) | `core-vX.Y.Z` | `opn.exe`, `install.ps1`, `install.sh` |
| **Giao diện Web / Desktop App** (`console/`) | `console-vX.Y.Z` | `opn web` (`web.zip`), `opn desk` (`Setup.exe`, `portable.zip`) |

---

## Bước 1: Kiểm tra & đẩy code lên `main`

1. Chạy CI local trước khi push (tránh đẩy lên GitHub mới báo lỗi):
   ```bash
   node scripts/local-ci.mjs all
   ```
2. Đảm bảo tunnel đang bật (`tunnel status`), commit `console/` trước rồi mới commit repo gốc `operon/`:
   ```bash
   # Nếu có sửa trong console/
   git -C console spush origin main

   # Đẩy repo gốc operon
   git spush origin main
   ```

---

## Bước 2: Gắn tag phát hành

### A. Phát hành CLI (`core-vX.Y.Z`)
1. Tăng `version` trong [`crates/cli/Cargo.toml`](../crates/cli/Cargo.toml).
   *(Nếu có sửa API Gateway, nhớ chạy `OPERON_UPDATE_OPENAPI=1 cargo test -p operon --lib test_openapi_spec_generation` rồi commit trước.)*
2. Đẩy tag lên GitHub để tự build:
   ```bash
   git tag core-vX.Y.Z origin/main
   git spush origin core-vX.Y.Z
   ```

### B. Phát hành Web & Desktop (`console-vX.Y.Z`)
1. **Tăng version:**
   - **Cách 1 (tự động trên GitHub):** Vào tab **Actions** -> chạy workflow `Release: console prepare` -> nhập version (vd: `5.8.2` hoặc `5.9.0-beta.1`) -> chờ CI xanh rồi merge PR vào `main`.
   - **Cách 2 (làm ở máy):**
     ```bash
     pnpm --dir console release:version X.Y.Z
     # Commit & push cả console lẫn operon lên main
     ```
2. **Đẩy tag để build & đóng gói:**
   ```bash
   git fetch origin main
   git tag console-vX.Y.Z origin/main
   git spush origin console-vX.Y.Z
   ```
3. **Duyệt phát hành (chỉ cần với bản `stable`):**
   - Tag `-beta.*` tự động đăng lên kênh `beta`.
   - Tag `stable` (`console-vX.Y.Z`) cần vào **GitHub Actions** -> bấm **Approve** ở bước `Publish immutable release` (`release-stable`).

---

## Bước 3: Kiểm tra bản mới đã lên chưa

Chạy lệnh sau để xem danh sách tag, asset và link cài đặt mới nhất:

```bash
node scripts/releases.mjs --commands
```

Phía người dùng cuối cập nhật bằng:
- **Cài mới CLI:** `irm https://github.com/operon-system/operon/releases/latest/download/install.ps1 | iex`
- **Mở Web UI / Desktop:** `opn web` hoặc `opn desk`
- **Tự cập nhật:** `opn update --all`

---

## Khi gặp sự cố & Tra cứu kỹ thuật

### Xử lý sự cố thường gặp (`Release: manage` trên GitHub Actions)
Chạy tay workflow [`console-release-manage.yml`](../.github/workflows/console-release-manage.yml) và chọn action tương ứng:

| Tình huống | Chọn Action | Ghi chú |
| :--- | :--- | :--- |
| Bản vừa phát hành bị lỗi, cần gỡ khỏi kênh | `revoke` | Bắt buộc ghi lý do (`reason`). Để khách tự cập nhật đè lên, hãy phát hành bản patch cao hơn. |
| Đẩy một bản `beta` đã ổn lên `stable` | `promote` | Không cho phép hạ phiên bản (downgrade) hoặc đưa tag `-beta` lên `stable`. |
| Build release xong nhưng chưa hiện trong feed | `reconcile` | Đăng ký lại GitHub Release vào nhánh `release-state`. |
| Dọn bớt bản `nightly` cũ | `prune` | Tự chạy Chủ nhật hàng tuần; luôn giữ tối thiểu 14 bản nightly và các bản trong 30 ngày (`stable`/`beta` không bao giờ bị xóa). |

### Thử nghiệm cập nhật tại máy (không cần push GitHub)
```bash
pnpm --dir console updater:simulate --server-only --apply-config
```
Mở `pnpm --dir console dev:desktop` để test luồng tải/verify Minisign; nhấn `Ctrl+C` để khôi phục `tauri.conf.json`.

### Bản đồ file & workflow (dành cho người sửa CI)

| Thành phần | Vị trí |
| :--- | :--- |
| Version CLI | [`crates/cli/Cargo.toml`](../crates/cli/Cargo.toml) |
| Version Web / Desktop | `console/release/version.json` |
| Workflow build CLI (`core-v*`) | [`.github/workflows/release.yml`](../.github/workflows/release.yml) |
| Workflow build Console (`console-v*`) | [`.github/workflows/console-release.yml`](../.github/workflows/console-release.yml) |
| Trạng thái channel & file `latest.json` | Nhánh `release-state` (`registry.json`, `updates/<channel>/latest.json`) |
| Deploy Web Pages (khi push `main`) | [`.github/workflows/console-deploy-pages.yml`](../.github/workflows/console-deploy-pages.yml) |
| Thiết lập secret / env GitHub (chạy 1 lần) | `node console/scripts/release/configure-github.mjs --apply` |
