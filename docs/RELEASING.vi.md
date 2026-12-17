# Hướng dẫn Release hàng ngày

Operon phát hành **1 kênh chính thức (`stable`)** cho 2 thành phần riêng:

| Bạn vừa sửa gì? | Phát hành bằng tag nào? | Đầu ra cho người dùng |
| :--- | :--- | :--- |
| **Rust / CLI / Gateway** (`crates/`, `opn.exe`) | `core-vX.Y.Z` | `opn.exe`, `install.ps1`, `install.sh` |
| **Giao diện Web / Desktop App** (`console/`) | `console-vX.Y.Z` | `opn web` (`web.zip`), `opn desk` (`Setup.exe`, `portable.zip`) |

---

## Bước 1: Kiểm tra & đẩy code lên `main`

```bash
node scripts/local-ci.mjs all
```

Sau đó đẩy code qua proxy (`tunnel status` đang `ONLINE`), luôn đẩy `console/` trước rồi mới đẩy `operon/`:

```bash
# Nếu có sửa trong console/
git -C console spush origin main

# Đẩy repo gốc operon
git spush origin main
```

---

## Bước 2: Đánh tag phát hành (`tag ++` tự động)

Không cần sửa file version bằng tay — GitHub Actions tự lấy version từ tên tag. Có sẵn script tự tăng tag (`patch`, hoặc thêm `--minor` / `--major`) và push qua `git spush`:

```bash
# 1. Xem trước tag kế tiếp (an toàn, chưa push)
node scripts/releases.mjs --next all

# 2. Tự đẩy main + tạo tag ++ và push lên GitHub (chọn core | console | all)
node scripts/releases.mjs --next core --push
node scripts/releases.mjs --next console --push
node scripts/releases.mjs --next all --push
```

*(Nếu muốn tự gõ tay: `git tag core-vX.Y.Z origin/main && git spush origin core-vX.Y.Z` hoặc `console-vX.Y.Z`; nhớ sync `crates/cli/openapi.json` ở Bước 1 nếu có sửa API Gateway.)*

---

## Bước 3: Kiểm tra kết quả

```bash
node scripts/releases.mjs --commands
```

Phía người dùng cuối:
- **Cài mới CLI:** `irm https://github.com/operon-system/operon/releases/latest/download/install.ps1 | iex`
- **Mở giao diện / cập nhật:** `opn web`, `opn desk`, hoặc `opn update --all`

> **Nếu bản vừa phát hành gặp lỗi:** không sửa đè tag cũ — chỉ cần sửa bug trên `main` rồi phát hành bản patch cao hơn (`X.Y.Z+1`).

---

## Tra cứu nhanh (khi cần thử local hoặc sửa CI)

```bash
# Thử nghiệm cập nhật Desktop tại máy không cần push GitHub
pnpm --dir console updater:simulate --server-only --apply-config
```

| Thành phần | Vị trí |
| :--- | :--- |
| Workflow build CLI (`core-v*`) | [`.github/workflows/release.yml`](../.github/workflows/release.yml) |
| Workflow build Console (`console-v*`) | [`.github/workflows/console-release.yml`](../.github/workflows/console-release.yml) |
| Deploy Web Pages (khi push `main`) | [`.github/workflows/console-deploy-pages.yml`](../.github/workflows/console-deploy-pages.yml) |
| Feed cập nhật Desktop (`tauri.conf.json`) | Nhánh `release-state/updates/stable/latest.json` (tự cập nhật khi publish `console-v*`) |
