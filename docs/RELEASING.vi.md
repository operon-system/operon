# Quy trình Release Hàng Ngày (Operon CLI & Console)

Tài liệu tiếng Việt chính thức (SSOT) cho quy trình kiểm tra local, tạo tag, và phát hành bản build trên GitHub cho cả **CLI/Gateway (`core-v*`)** và **Desktop + Web Console (`console-v*`)**.

Hướng dẫn setup/contribution tổng quan xem tại [`CONTRIBUTING.md`](../CONTRIBUTING.md).

---

## 1. Tổng quan 3 luồng CI/CD trên GitHub (`operon-system/operon`)

Mọi workflow release tập trung tại `.github/workflows/` của repo gốc `operon`:

| Sản phẩm / Tag | Workflow | Trigger thực tế | Kết quả xuất ra |
| :--- | :--- | :--- | :--- |
| **CLI & Gateway** (`core-v*`) | [`.github/workflows/release.yml`](../.github/workflows/release.yml) | Push tag `core-v*` hoặc chạy tay (`workflow_dispatch`) | `opn.exe` (asset `operon-windows-x64.exe`), `install.ps1`, `install.sh`, `SHA256SUMS.txt` |
| **Desktop & Web Console** (`console-v*`) | [`.github/workflows/console-release.yml`](../.github/workflows/console-release.yml) | Push tag `console-v*` hoặc chạy tay (`workflow_dispatch`) | `Operon-*-setup.exe` (+ `.sig` Minisign), `portable.zip`, `Operon-*-web.zip`, `release-manifest.json`, `latest.json`, `checksums.sha256` + cập nhật nhánh `release-state` |
| **Chuẩn bị PR tăng version Console** | [`.github/workflows/console-release-prepare.yml`](../.github/workflows/console-release-prepare.yml) | Chạy tay (`workflow_dispatch`, nhập `version`) | Mở PR tăng `console/release/version.json` & kích hoạt `console-quality.yml` |
| **Quản lý channel** (`promote` / `revoke` / `prune`) | [`.github/workflows/console-release-manage.yml`](../.github/workflows/console-release-manage.yml) | Chạy tay hoặc cron Chủ nhật 04:17 UTC | Cập nhật `release-state/registry.json` & `updates/<channel>/latest.json` (`stable`, `beta`, `nightly`) |
| **Landing / Web Pages** | [`.github/workflows/console-deploy-pages.yml`](../.github/workflows/console-deploy-pages.yml) | Push `main` (có thay đổi trong `console`) | Deploy lên Cloudflare Pages |

> **Lưu ý nguồn sự thật (`version`):**
> - CLI đọc từ `crates/cli/Cargo.toml` (`version = "X.Y.Z"`).
> - Desktop/Web Console đọc từ `console/release/version.json` (sync bằng `pnpm --dir console release:version X.Y.Z`).
> - Tag phải khớp đúng version trong file cấu hình tương ứng và **không tag đè** version đã phát hành.

---

## 2. Checklist bắt buộc trước khi push / tạo release

1. **Commit submodule trước, root sau:**
   - Nếu có thay đổi trong `console/`, commit trong `console/` trước -> push `console` -> sau đó commit con trỏ `console` ở repo gốc `operon` rồi push `operon`.
2. **Chạy CI local đầy đủ (tránh lên GitHub Actions mới fail):**
   ```bash
   node scripts/local-ci.mjs all        # glossary, core (fmt, clippy -D warnings, test), console, docker
   gitleaks detect --no-banner --redact
   ```
   Hoặc chạy riêng từng phần khi sửa nhanh:
   ```bash
   node scripts/local-ci.mjs core
   node scripts/local-ci.mjs console
   ```
3. **Push qua tunnel SOCKS5 (`git spush`):**
   - Kiểm tra `tunnel status` đang `ONLINE` trước khi đẩy commit hoặc tag:
   ```bash
   git spush origin main
   ```

---

## 3. Các bước Release hàng ngày

### A. Phát hành bản CLI / Gateway mới (`core-vX.Y.Z`)
1. Cập nhật `version` trong `crates/cli/Cargo.toml` (nếu tăng phiên bản) và đồng bộ `crates/cli/openapi.json` nếu có thay đổi API (`OPERON_UPDATE_OPENAPI=1 cargo test -p operon --lib test_openapi_spec_generation`).
2. Chạy `node scripts/local-ci.mjs core` đạt xanh toàn bộ.
3. Commit và push lên `main`:
   ```bash
   git spush origin main
   ```
4. Tạo và push tag:
   ```bash
   git tag core-vX.Y.Z origin/main
   git spush origin core-vX.Y.Z
   ```
5. Theo dõi workflow **Release: Operon CLI** trên GitHub Actions hoàn tất.

### B. Phát hành bản Desktop & Web Console mới (`console-vX.Y.Z`)
1. **Bước 1 — Chuẩn bị version:**
   - Cách chuẩn: vào GitHub Actions -> chạy tay **Release: console prepare** ([`console-release-prepare.yml`](../.github/workflows/console-release-prepare.yml)) nhập version (ví dụ `5.8.2` hoặc `5.9.0-beta.1`), chờ CI xanh và merge PR vào `main`.
   - Hoặc tự bump local trong `console/`: `pnpm --dir console release:version X.Y.Z`, chạy `node scripts/local-ci.mjs console`, commit & push vào `console` và `operon`.
2. **Bước 2 — Gắn tag phát hành trên repo gốc `operon`:**
   ```bash
   git fetch origin main
   git tag console-vX.Y.Z origin/main
   git spush origin console-vX.Y.Z
   ```
3. **Bước 3 — Duyệt publish (chỉ áp dụng bản `stable`):**
   - Tag `-beta.*` tự publish prerelease lên channel `beta`.
   - Tag `stable` (`console-vX.Y.Z`) cần Admin vào GitHub Actions **Approve** environment `release-stable` ở job **Publish immutable release**.

---

## 4. Kiểm tra & xử lý sự cố sau release

- **Xem trạng thái release & lệnh cài đặt hiện hành:**
  ```bash
  node scripts/releases.mjs --commands
  ```
- **Hoàn tác / Chuyển kênh (`promote` / `revoke` / `reconcile`):**
  - Chạy tay workflow [`console-release-manage.yml`](../.github/workflows/console-release-manage.yml) trên GitHub Actions:
    - `promote`: đẩy channel (`stable` / `beta` / `nightly`) sang một tag hợp lệ có sẵn (không downgrade; không đưa bản prerelease lên `stable`).
    - `revoke`: thu hồi một bản lỗi (bắt buộc nhập `reason`; máy đã cài bản lỗi cần phát hành bản patch cao hơn).
    - `reconcile`: đăng ký lại GitHub Release đã publish vào nhánh `release-state` nếu bước cập nhật state bị lỗi mạng.
    - `prune`: giữ tối thiểu 14 bản nightly và các build trong 30 ngày; không bao giờ xóa `stable`, `beta`, hoặc bản đang gán trên channel.
- **Ký Minisign & Bootstrap Repo (`one-time`):**
  - Mỗi release Console đều được ký SHA-256 + Ed25519 Minisign (`TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`) và kiểm tra chữ ký qua `pnpm --dir console release:verify`.
  - Thiết lập biến/environment trên GitHub một lần: `node console/scripts/release/configure-github.mjs --apply`.
- **Lệnh cài / cập nhật phía người dùng cuối:**
  - Cài CLI (PowerShell): `irm https://github.com/operon-system/operon/releases/latest/download/install.ps1 | iex`
  - Mở giao diện Web (`:5320`): `opn web` | Mở Desktop App: `opn desk` | Tự cập nhật: `opn update --all`

---

## 5. Mô phỏng Updater Local

Kiểm thử ký Minisign, server `latest.json` (`http://127.0.0.1:4567/latest.json`) và luồng tự cập nhật không cần CI hay key production:

```bash
pnpm --dir console updater:simulate                                # Generate, serve và tự verify trong một lần
pnpm --dir console updater:simulate --server-only --apply-config   # Chạy server test cùng pnpm dev:desktop (Ctrl+C tự khôi phục tauri.conf.json)
```
