use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct GridSettings {
    pub enabled: bool,
    /// Layout mode: "auto" (fit live window count) or "fixed" (use matrix columns x rows)
    pub mode: String,
    pub matrix: GridMatrix,
    pub display: DisplaySettings,
    pub behavior: GridBehavior,
}

impl Default for GridSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            mode: "auto".to_string(),
            matrix: GridMatrix::default(),
            display: DisplaySettings::default(),
            behavior: GridBehavior::default(),
        }
    }
}

impl GridSettings {
    /// Normalizes mode/margin and validates matrix bounds & scale factor for both settings PATCH and tile endpoints.
    pub fn normalize_and_validate(&mut self) -> Result<(), String> {
        let grid_mode = self.mode.trim().to_ascii_lowercase();
        if !grid_mode.is_empty() && grid_mode != "auto" && grid_mode != "fixed" {
            return Err("grid.mode must be \"auto\" or \"fixed\"".to_string());
        }
        self.mode = if grid_mode == "fixed" {
            "fixed".to_string()
        } else {
            "auto".to_string()
        };
        if !(1..=12).contains(&self.matrix.columns) {
            return Err("grid.matrix.columns must be between 1 and 12".to_string());
        }
        if !(1..=12).contains(&self.matrix.rows) {
            return Err("grid.matrix.rows must be between 1 and 12".to_string());
        }
        self.display.margin = self.display.margin.min(64);
        if !self.behavior.scale_factor.is_finite()
            || !(0.25..=3.0).contains(&self.behavior.scale_factor)
        {
            return Err("grid.behavior.scaleFactor must be between 0.25 and 3.0".to_string());
        }
        Ok(())
    }

    /// Computes effective `(columns, rows)` for `active_count` sessions based on `grid.mode`.
    pub fn calculate_grid_dimensions(&self, active_count: usize) -> (u32, u32) {
        if self.mode.eq_ignore_ascii_case("fixed") {
            return (self.matrix.columns.max(1), self.matrix.rows.max(1));
        }
        let n = active_count.max(1);
        match n {
            1 => (1, 1),
            2 => (2, 1),
            3 | 4 => (2, 2),
            5 | 6 => (3, 2),
            7..=9 => (3, 3),
            _ => {
                let cols = (n as f64).sqrt().ceil() as u32;
                let rows = ((n as f64) / f64::from(cols.max(1))).ceil() as u32;
                (cols.max(1), rows.max(1))
            }
        }
    }

    /// Computes `(left, top, width, height)` for `slot_index` across fixed matrix dimensions
    /// without stacking overflow slots squarely at `(0, 0)` (applies controlled cascade offsets).
    pub fn calculate_slot_bounds(&self, slot_index: u32) -> (i32, i32, u32, u32) {
        let cols = self.matrix.columns.max(1);
        let rows = self.matrix.rows.max(1);
        self.bounds_in_grid(slot_index, cols, rows)
    }

    /// Computes `(left, top, width, height)` for `slot_index` considering `active_count` sessions.
    pub fn calculate_slot_bounds_for_count(
        &self,
        slot_index: u32,
        active_count: usize,
    ) -> (i32, i32, u32, u32) {
        let (cols, rows) = self.calculate_grid_dimensions(active_count);
        self.bounds_in_grid(slot_index, cols, rows)
    }

    fn bounds_in_grid(&self, slot_index: u32, cols: u32, rows: u32) -> (i32, i32, u32, u32) {
        let total_slots = (cols * rows).max(1);
        let layer = slot_index / total_slots;
        let in_page_index = slot_index % total_slots;

        let col = in_page_index % cols;
        let row = in_page_index / cols;

        let margin = self.display.margin;
        let total_margin_x = margin * (cols + 1);
        let total_margin_y = margin * (rows + 1);

        let available_w = self.display.screen_width.saturating_sub(total_margin_x);
        let available_h = self.display.screen_height.saturating_sub(total_margin_y);

        let (slot_w, slot_h, base_x, base_y) =
            if margin == 0 && available_w >= cols * 200 && available_h >= rows * 150 {
                let x0 = (col * available_w) / cols;
                let x1 = ((col + 1) * available_w) / cols;
                let y0 = (row * available_h) / rows;
                let y1 = ((row + 1) * available_h) / rows;
                (
                    x1 - x0,
                    y1 - y0,
                    self.display.offset_x + x0 as i32,
                    self.display.offset_y + y0 as i32,
                )
            } else {
                let raw_w = available_w / cols;
                let raw_h = available_h / rows;
                let slot_w = if available_w > 0 && available_w < cols * 200 {
                    raw_w.max(1)
                } else {
                    raw_w.max(200)
                };
                let slot_h = if available_h > 0 && available_h < rows * 150 {
                    raw_h.max(1)
                } else {
                    raw_h.max(150)
                };
                (
                    slot_w,
                    slot_h,
                    self.display.offset_x + (margin + col * (slot_w + margin)) as i32,
                    self.display.offset_y + (margin + row * (slot_h + margin)) as i32,
                )
            };

        // Cascade overflowing windows (+32px) while clamping strictly inside the region boundary.
        let cascade_offset = (layer as i32).saturating_mul(32);
        let region_right =
            self.display.offset_x + self.display.screen_width.saturating_sub(margin) as i32;
        let region_bottom =
            self.display.offset_y + self.display.screen_height.saturating_sub(margin) as i32;
        let max_cascade_x = region_right
            .saturating_sub(base_x.saturating_add(slot_w as i32))
            .max(0);
        let max_cascade_y = region_bottom
            .saturating_sub(base_y.saturating_add(slot_h as i32))
            .max(0);

        let pos_x = base_x + cascade_offset.min(max_cascade_x);
        let pos_y = base_y + cascade_offset.min(max_cascade_y);

        (pos_x, pos_y, slot_w, slot_h)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct GridMatrix {
    pub columns: u32,
    pub rows: u32,
}

impl Default for GridMatrix {
    fn default() -> Self {
        Self {
            columns: 3,
            rows: 2,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct DisplaySettings {
    pub screen_width: u32,
    pub screen_height: u32,
    pub offset_x: i32,
    pub offset_y: i32,
    pub margin: u32,
    pub monitor_index: u32,
}

impl Default for DisplaySettings {
    fn default() -> Self {
        Self {
            screen_width: 1920,
            screen_height: 1080,
            offset_x: 0,
            offset_y: 0,
            margin: 0,
            monitor_index: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct GridBehavior {
    pub auto_recycle_slots: bool,
    pub enforce_cdp_bounds: bool,
    pub scale_factor: f64,
}

impl Default for GridBehavior {
    fn default() -> Self {
        Self {
            auto_recycle_slots: true,
            enforce_cdp_bounds: true,
            scale_factor: 1.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_calculate_slot_bounds() {
        let grid = GridSettings {
            enabled: true,
            mode: "fixed".to_string(),
            matrix: GridMatrix {
                columns: 3,
                rows: 2,
            },
            display: DisplaySettings {
                screen_width: 1920,
                screen_height: 1080,
                offset_x: 0,
                offset_y: 0,
                margin: 8,
                monitor_index: 0,
            },
            behavior: GridBehavior {
                auto_recycle_slots: true,
                enforce_cdp_bounds: true,
                scale_factor: 1.0,
            },
        };

        let (x0, y0, w0, h0) = grid.calculate_slot_bounds(0);
        assert_eq!(x0, 8);
        assert_eq!(y0, 8);
        assert_eq!(w0, 629);
        assert_eq!(h0, 528);

        let (x1, y1, w1, h1) = grid.calculate_slot_bounds(1);
        assert_eq!(x1, 8 + 629 + 8);
        assert_eq!(y1, 8);
        assert_eq!(w1, 629);
        assert_eq!(h1, 528);

        let (x3, y3, w3, h3) = grid.calculate_slot_bounds(3);
        assert_eq!(x3, 8);
        assert_eq!(y3, 8 + 528 + 8);
        assert_eq!(w3, 629);
        assert_eq!(h3, 528);

        // Overflow slots cascade +32px instead of stacking identically onto slot 0
        let (x6, y6, _, _) = grid.calculate_slot_bounds(6);
        assert_eq!(x6, x0 + 32);
        assert_eq!(y6, y0 + 32);
    }

    #[test]
    fn test_auto_fit_grid_dimensions_scale_with_window_count() {
        let grid = GridSettings::default();
        assert_eq!(grid.calculate_grid_dimensions(1), (1, 1));
        assert_eq!(grid.calculate_grid_dimensions(2), (2, 1));
        assert_eq!(grid.calculate_grid_dimensions(4), (2, 2));
        assert_eq!(grid.calculate_grid_dimensions(6), (3, 2));
        assert_eq!(grid.calculate_grid_dimensions(8), (3, 3));
    }

    #[test]
    fn test_calculate_slot_bounds_zero_dimensions_no_panic() {
        let grid = GridSettings {
            enabled: true,
            mode: "fixed".to_string(),
            matrix: GridMatrix {
                columns: 0,
                rows: 0,
            },
            display: DisplaySettings {
                screen_width: 0,
                screen_height: 0,
                offset_x: -10,
                offset_y: -20,
                margin: 50,
                monitor_index: 0,
            },
            behavior: GridBehavior {
                auto_recycle_slots: true,
                enforce_cdp_bounds: true,
                scale_factor: 1.0,
            },
        };

        let (x, y, w, h) = grid.calculate_slot_bounds(999);
        assert!(w >= 200);
        assert!(h >= 150);
        assert_eq!(x, -10 + 50);
        assert_eq!(y, -20 + 50);
    }

    #[test]
    fn test_calculate_slot_bounds_overflow_cascades_deterministically() {
        let grid = GridSettings {
            enabled: true,
            mode: "fixed".to_string(),
            matrix: GridMatrix {
                columns: 2,
                rows: 2,
            },
            display: DisplaySettings::default(),
            behavior: GridBehavior {
                auto_recycle_slots: false,
                enforce_cdp_bounds: true,
                scale_factor: 1.0,
            },
        };

        let (x0, y0, w0, h0) = grid.calculate_slot_bounds(0);
        let (x4, y4, w4, h4) = grid.calculate_slot_bounds(4);
        assert_eq!(w0, w4);
        assert_eq!(h0, h4);
        assert!(x4 > x0);
        assert!(y4 > y0);
    }

    #[test]
    fn test_bounds_in_grid_never_overflows_compact_region() {
        let mut grid = GridSettings {
            mode: "fixed".to_string(),
            matrix: GridMatrix {
                columns: 4,
                rows: 3,
            },
            ..Default::default()
        };
        grid.display.offset_x = 100;
        grid.display.offset_y = 50;
        grid.display.screen_width = 600;
        grid.display.screen_height = 360;
        grid.display.margin = 10;

        for slot in 0..12 {
            let (x, y, w, h) = grid.calculate_slot_bounds(slot);
            assert!(x >= 100, "slot {slot} x={x} out of left bound");
            assert!(y >= 50, "slot {slot} y={y} out of top bound");
            assert!(
                x + w as i32 <= 700,
                "slot {slot} right={} exceeded 700",
                x + w as i32
            );
            assert!(
                y + h as i32 <= 410,
                "slot {slot} bottom={} exceeded 410",
                y + h as i32
            );
        }
    }

    #[test]
    fn test_bounds_in_grid_zero_margin_distributes_remainder_pixels() {
        let mut grid = GridSettings {
            mode: "fixed".to_string(),
            matrix: GridMatrix {
                columns: 3,
                rows: 3,
            },
            ..Default::default()
        };
        grid.display.screen_width = 1366;
        grid.display.screen_height = 769;
        grid.display.margin = 0;

        let widths: Vec<u32> = (0..3)
            .map(|col| grid.calculate_slot_bounds(col).2)
            .collect();
        assert_eq!(widths.iter().sum::<u32>(), 1366);
        assert_eq!(grid.calculate_slot_bounds(2).0 + widths[2] as i32, 1366);

        let heights: Vec<u32> = (0..3)
            .map(|row| grid.calculate_slot_bounds(row * 3).3)
            .collect();
        assert_eq!(heights.iter().sum::<u32>(), 769);
        assert_eq!(grid.calculate_slot_bounds(6).1 + heights[2] as i32, 769);
    }

    #[test]
    fn test_overflow_layers_never_exit_region_bounds() {
        let mut grid = GridSettings {
            mode: "fixed".to_string(),
            matrix: GridMatrix {
                columns: 2,
                rows: 2,
            },
            ..Default::default()
        };
        grid.display.offset_x = 1920;
        grid.display.offset_y = 0;
        grid.display.screen_width = 1920;
        grid.display.screen_height = 1032;
        grid.display.margin = 0;

        for slot in 0..16 {
            let (x, y, w, h) = grid.calculate_slot_bounds(slot);
            assert!(x >= 1920, "slot {slot} x={x} < 1920");
            assert!(y >= 0, "slot {slot} y={y} < 0");
            assert!(
                x + w as i32 <= 3840,
                "slot {slot} right={} exceeded 3840",
                x + w as i32
            );
            assert!(
                y + h as i32 <= 1032,
                "slot {slot} bottom={} exceeded 1032",
                y + h as i32
            );
        }
    }
}
