//! Paints the menu in the colors of the window. Windows keeps the menu itself:
//! its keys, its accessibility and its commands.
use std::{ffi::c_void, mem::size_of};

use tiny_skia::{
    Color, FillRule, GradientStop, LineCap, LineJoin, LinearGradient, Paint, Path, PathBuilder,
    Pixmap, Point, Rect, SpreadMode, Stroke, Transform,
};
use tray_icon::{
    TrayIcon,
    menu::{ContextMenu as _, Menu},
};
use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Gdi::{
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateSolidBrush, DIB_RGB_COLORS, DT_CALCRECT,
            DT_CENTER, DT_END_ELLIPSIS, DT_HIDEPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteObject,
            DrawTextW, ExcludeClipRect, HBRUSH, HDC, SetBkMode, SetDIBitsToDevice, SetTextColor,
            TRANSPARENT,
        },
        System::Threading::GetCurrentThreadId,
        UI::{
            Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
            Controls::{
                DRAWITEMSTRUCT, MEASUREITEMSTRUCT, ODS_CHECKED, ODS_DISABLED, ODS_FLAGS,
                ODS_GRAYED, ODS_SELECTED, ODT_MENU,
            },
            HiDpi::GetDpiForWindow,
            Shell::{DefSubclassProc, SetWindowSubclass},
            WindowsAndMessaging::{
                GUI_INMENUMODE, GUITHREADINFO, GetGUIThreadInfo, GetMenuItemCount,
                GetMenuItemInfoW, HMENU, MENUINFO, MENUITEMINFOW, MFT_OWNERDRAW, MFT_SEPARATOR,
                MIIM_DATA, MIIM_FTYPE, MIIM_STRING, MIIM_SUBMENU, MIM_APPLYTOSUBMENUS,
                MIM_BACKGROUND, MIM_STYLE, MNS_NOCHECK, SPI_GETHIGHCONTRAST,
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SetMenuInfo, SetMenuItemInfoW,
                SystemParametersInfoW, WM_DRAWITEM, WM_MEASUREITEM,
            },
        },
    },
    core::PWSTR,
};

type Rgb = [u8; 3];

const BACKGROUND: Rgb = [0x12, 0x0e, 0x20];
const LINE: Rgb = [0x33, 0x2a, 0x52];
const CAP: Rgb = [0x25, 0x1d, 0x40];
const TEXT: Rgb = [0xf2, 0xef, 0xff];
const FAINT: Rgb = [0x9a, 0x93, 0xb8];
const LILAC: Rgb = [0xcf, 0xc3, 0xff];
const PURPLE: Rgb = [0x8b, 0x6c, 0xff];
const GREEN: Rgb = [0x5d, 0xff, 0xab];
const INK: Rgb = [0x07, 0x06, 0x0e];

// Sizes at 96 DPI.
const WIDTH: i32 = 336;
const ROW: i32 = 38;
const LINE_ROW: i32 = 13;
const INSET: i32 = 16;
const ICON: i32 = 18;
const GAP: i32 = 12;
/// The light of a row that can be on, and the arrow of a group.
const END: i32 = 16;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum Glyph {
    Mark = 1,
    Desktop,
    Game,
    Keep,
    Loadout,
    Taskbar,
    Icons,
    Wallpaper,
    Windows,
    Sound,
    Settings,
    Update,
    Check,
    Quit,
}

impl Glyph {
    const ALL: [Self; 14] = [
        Self::Mark,
        Self::Desktop,
        Self::Game,
        Self::Keep,
        Self::Loadout,
        Self::Taskbar,
        Self::Icons,
        Self::Wallpaper,
        Self::Windows,
        Self::Sound,
        Self::Settings,
        Self::Update,
        Self::Check,
        Self::Quit,
    ];
}

/// What to paint beside the text of a row.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Look {
    pub glyph: Option<Glyph>,
    /// Has a light that is on or off.
    pub toggle: bool,
    /// Opens more rows.
    pub group: bool,
}

impl Look {
    /// Windows hands one number per row back. It is zero for a line.
    fn pack(self, place: usize) -> usize {
        let glyph = self.glyph.map_or(0, |glyph| glyph as usize);
        (place + 1) | glyph << 8 | usize::from(self.toggle) << 16 | usize::from(self.group) << 17
    }

    fn unpack(data: usize) -> Option<(usize, Self)> {
        let place = (data & 0xff).checked_sub(1)?;
        let look = Self {
            glyph: (data >> 8 & 0xff)
                .checked_sub(1)
                .and_then(|i| Glyph::ALL.get(i).copied()),
            toggle: data >> 16 & 1 != 0,
            group: data >> 17 & 1 != 0,
        };
        Some((place, look))
    }
}

pub struct Brush(HBRUSH);

impl Drop for Brush {
    fn drop(&mut self) {
        // SAFETY: the menu that used the brush is gone by now.
        let _ = unsafe { DeleteObject(self.0.into()) };
    }
}

/// Whether a menu of this thread is on screen.
pub fn is_menu_open() -> bool {
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `info` outlives this synchronous call.
    unsafe { GetGUIThreadInfo(GetCurrentThreadId(), &mut info) }.is_ok()
        && info.flags.contains(GUI_INMENUMODE)
}

fn is_high_contrast() -> bool {
    let mut contrast = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    // SAFETY: `contrast` outlives this synchronous call and has its size set.
    let result = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            contrast.cbSize,
            Some((&raw mut contrast).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS::default(),
        )
    };
    result.is_ok() && contrast.dwFlags.contains(HCF_HIGHCONTRASTON)
}

/// Takes over the look of `menu`. The menu needs the brush for as long as it
/// lives. Without one, it keeps the colors of the system.
pub fn style(icon: &TrayIcon, menu: &Menu, looks: &[Look]) -> Option<Brush> {
    if is_high_contrast() {
        return None;
    }
    let window = HWND(icon.window_handle().cast());
    // SAFETY: both handles belong to this thread. The subclass keeps no data
    // and goes with the window of the icon.
    unsafe {
        if !SetWindowSubclass(window, Some(answer), 1, 0).as_bool() {
            return None;
        }
        let brush = Brush(CreateSolidBrush(color(BACKGROUND)));
        let popup = HMENU(menu.hpopupmenu() as *mut c_void);
        let info = MENUINFO {
            cbSize: size_of::<MENUINFO>() as u32,
            fMask: MIM_BACKGROUND | MIM_APPLYTOSUBMENUS | MIM_STYLE,
            dwStyle: MNS_NOCHECK,
            hbrBack: brush.0,
            ..Default::default()
        };
        let _ = SetMenuInfo(popup, &info);
        prepare(popup, &mut looks.iter());
        Some(brush)
    }
}

/// # Safety
/// `menu` must be alive and not on screen.
unsafe fn prepare<'a>(menu: HMENU, looks: &mut impl Iterator<Item = &'a Look>) {
    // SAFETY: the item information outlives each synchronous call.
    unsafe {
        for place in 0..GetMenuItemCount(Some(menu)).max(0) as u32 {
            let mut item = MENUITEMINFOW {
                cbSize: size_of::<MENUITEMINFOW>() as u32,
                fMask: MIIM_FTYPE | MIIM_SUBMENU,
                ..Default::default()
            };
            let look = looks.next().copied().unwrap_or_default();
            if GetMenuItemInfoW(menu, place, true, &mut item).is_err() {
                continue;
            }
            if !item.hSubMenu.is_invalid() {
                prepare(item.hSubMenu, looks);
            }
            let is_line = item.fType.contains(MFT_SEPARATOR);
            item.dwItemData = if is_line {
                0
            } else {
                look.pack(place as usize)
            };
            item.fMask = MIIM_FTYPE | MIIM_DATA;
            item.fType |= MFT_OWNERDRAW;
            let _ = SetMenuItemInfoW(menu, place, true, &item);
        }
    }
}

unsafe extern "system" fn answer(
    window: HWND,
    message: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    // SAFETY: Windows passes the structure of each message, which is alive
    // until the answer. Only menus send these messages without a control.
    unsafe {
        if w.0 == 0 && l.0 != 0 {
            let scale = GetDpiForWindow(window).max(96) as f32 / 96.;
            if message == WM_MEASUREITEM {
                let item = &mut *(l.0 as *mut MEASUREITEMSTRUCT);
                if item.CtlType == ODT_MENU {
                    let height = if item.itemData == 0 { LINE_ROW } else { ROW };
                    item.itemWidth = (WIDTH as f32 * scale).round() as u32;
                    item.itemHeight = (height as f32 * scale).round() as u32;
                    return LRESULT(1);
                }
            } else if message == WM_DRAWITEM {
                let item = &*(l.0 as *const DRAWITEMSTRUCT);
                if item.CtlType == ODT_MENU {
                    draw(item, scale);
                    return LRESULT(1);
                }
            }
        }
        DefSubclassProc(window, message, w, l)
    }
}

/// # Safety
/// `item` must come from Windows with a menu and a device context in use.
unsafe fn draw(item: &DRAWITEMSTRUCT, scale: f32) {
    let has = |state: ODS_FLAGS| item.itemState.0 & state.0 != 0;
    let state = State {
        selected: has(ODS_SELECTED),
        disabled: has(ODS_DISABLED) || has(ODS_GRAYED),
        on: has(ODS_CHECKED),
    };
    let area = item.rcItem;
    let (width, height) = (area.right - area.left, area.bottom - area.top);
    let row = Look::unpack(item.itemData);
    let mut text = [0u16; 256];
    let mut length = 0;
    if let Some((place, _)) = row {
        let mut info = MENUITEMINFOW {
            cbSize: size_of::<MENUITEMINFOW>() as u32,
            fMask: MIIM_STRING,
            dwTypeData: PWSTR(text.as_mut_ptr()),
            cch: text.len() as u32,
            ..Default::default()
        };
        // SAFETY: Windows names the menu of an owner-drawn row as its window.
        let menu = HMENU(item.hwndItem.0);
        if unsafe { GetMenuItemInfoW(menu, place as u32, true, &mut info) }.is_ok() {
            length = info.cch.min(255) as usize;
        }
    }
    let mut parts = text[..length].splitn(2, |unit| *unit == u16::from(b'\t'));
    let mut label = parts.next().unwrap_or_default().to_vec();
    let mut badge = parts.next().unwrap_or_default().to_vec();
    let flags = DT_SINGLELINE | DT_VCENTER | DT_HIDEPREFIX;

    // SAFETY: every buffer outlives its synchronous call.
    unsafe {
        let mut badge_width = 0;
        if !badge.is_empty() {
            let mut size = RECT::default();
            DrawTextW(item.hDC, &mut badge, &mut size, DT_SINGLELINE | DT_CALCRECT);
            badge_width = size.right + (16. * scale) as i32;
        }
        let look = row.map(|(_, look)| look);
        if let Some(picture) = picture(width, height, scale, look, state, badge_width) {
            blit(item.hDC, area, &picture);
        }
        SetBkMode(item.hDC, TRANSPARENT);
        let px = |points: i32| (points as f32 * scale).round() as i32;
        let mut space = RECT {
            left: area.left + px(INSET),
            right: area.right - px(INSET),
            ..area
        };
        if look.is_some_and(|look| look.glyph.is_some()) {
            space.left += px(ICON + GAP);
        }
        if look.is_some_and(|look| look.toggle || look.group) {
            space.right -= px(END + GAP);
        }
        if !badge.is_empty() {
            let mut cap = RECT {
                left: space.right - badge_width,
                ..space
            };
            SetTextColor(item.hDC, color(state.badge()));
            DrawTextW(item.hDC, &mut badge, &mut cap, flags | DT_CENTER);
            space.right = cap.left - px(GAP);
        }
        if !label.is_empty() {
            SetTextColor(item.hDC, color(state.text()));
            DrawTextW(item.hDC, &mut label, &mut space, flags | DT_END_ELLIPSIS);
        }
        // Windows would paint an arrow of its own over the row of a group.
        ExcludeClipRect(item.hDC, area.left, area.top, area.right, area.bottom);
    }
}

fn color([r, g, b]: Rgb) -> COLORREF {
    COLORREF(u32::from_le_bytes([r, g, b, 0]))
}

/// # Safety
/// `dc` must be in use.
unsafe fn blit(dc: HDC, area: RECT, picture: &Pixmap) {
    let mut pixels = picture.data().to_vec();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let (width, height) = (picture.width(), picture.height());
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            // Negative for rows from the top.
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: the pixels match the size in `info` and outlive this call.
    unsafe {
        SetDIBitsToDevice(
            dc,
            area.left,
            area.top,
            width,
            height,
            0,
            0,
            0,
            height,
            pixels.as_ptr().cast(),
            &info,
            DIB_RGB_COLORS,
        );
    }
}

#[derive(Clone, Copy, Default)]
struct State {
    selected: bool,
    disabled: bool,
    on: bool,
}

impl State {
    /// The mode in use cannot be chosen, but it is what the menu is about.
    fn text(self) -> Rgb {
        match self {
            Self {
                disabled: true,
                on: true,
                ..
            } => GREEN,
            Self { disabled: true, .. } => FAINT,
            Self { selected: true, .. } => INK,
            _ => TEXT,
        }
    }

    fn glyph(self) -> Rgb {
        match self {
            Self {
                disabled: false,
                selected: true,
                ..
            } => INK,
            Self { on: true, .. } => GREEN,
            Self { disabled: true, .. } => FAINT,
            _ => LILAC,
        }
    }

    fn badge(self) -> Rgb {
        if self.disabled { FAINT } else { LILAC }
    }
}

/// Everything in a row except its text.
fn picture(
    width: i32,
    height: i32,
    scale: f32,
    look: Option<Look>,
    state: State,
    badge_width: i32,
) -> Option<Pixmap> {
    let mut picture = Pixmap::new(u32::try_from(width).ok()?, u32::try_from(height).ok()?)?;
    let [r, g, b] = BACKGROUND;
    picture.fill(Color::from_rgba8(r, g, b, 255));
    let mut pen = Pen {
        picture,
        at: Transform::from_scale(scale, scale),
    };
    let (width, height) = (width as f32 / scale, height as f32 / scale);
    let middle = height / 2.;
    let Some(look) = look else {
        let line = Rect::from_xywh(INSET as f32, middle, width - 2. * INSET as f32, 1. / scale)?;
        pen.fill(&PathBuilder::from_rect(line), LINE, 255);
        return Some(pen.picture);
    };
    let selected = state.selected && !state.disabled;
    if selected {
        pen.hover([5., 2., width - 10., height - 4.])?;
    } else if state.selected {
        let frame = bevel([5.5, 2.5, width - 11., height - 5.], 7.)?;
        pen.stroke(&frame, LINE, 1.);
    }
    let end = width - INSET as f32;
    if badge_width > 0 {
        let badge = badge_width as f32 / scale;
        let cap = bevel([end - badge, middle - 11., badge, 22.], 5.)?;
        pen.fill(&cap, if selected { INK } else { CAP }, 255);
    }
    if look.toggle {
        let light = bevel([end - END as f32, middle - 5., END as f32, 10.], 3.5)?;
        match (state.on, selected) {
            (true, false) => {
                pen.glow(&light, GREEN);
                pen.fill(&light, GREEN, 255);
            }
            (true, true) => pen.fill(&light, INK, 255),
            (false, _) => pen.stroke(&light, if selected { INK } else { FAINT }, 1.25),
        }
    }
    if look.group {
        let color = if selected { INK } else { LILAC };
        let arrow = [
            (end - 8., middle - 4.),
            (end - 4., middle),
            (end - 8., middle + 4.),
        ];
        pen.stroke(&lines(&[&arrow])?, color, 1.75);
    }
    if let Some(glyph) = look.glyph {
        let size = ICON as f32 / 24.;
        pen.at = pen
            .at
            .pre_translate(INSET as f32, middle - ICON as f32 / 2.)
            .pre_scale(size, size);
        pen.glyph(glyph, state.glyph(), selected)?;
    }
    Some(pen.picture)
}

fn bevel([x, y, w, h]: [f32; 4], cut: f32) -> Option<Path> {
    let (right, bottom) = (x + w, y + h);
    let mut path = PathBuilder::new();
    path.move_to(x + cut, y);
    for (x, y) in [
        (right - cut, y),
        (right, y + cut),
        (right, bottom - cut),
        (right - cut, bottom),
        (x + cut, bottom),
        (x, bottom - cut),
        (x, y + cut),
    ] {
        path.line_to(x, y);
    }
    path.close();
    path.finish()
}

fn lines(lines: &[&[(f32, f32)]]) -> Option<Path> {
    let mut path = PathBuilder::new();
    for line in lines {
        path.move_to(line[0].0, line[0].1);
        for (x, y) in &line[1..] {
            path.line_to(*x, *y);
        }
    }
    path.finish()
}

/// Part of a circle, clockwise in degrees from the top.
fn arc(x: f32, y: f32, radius: f32, from: f32, to: f32) -> Vec<(f32, f32)> {
    (0..=24)
        .map(|i| {
            let (sin, cos) = (from + (to - from) * i as f32 / 24.).to_radians().sin_cos();
            (x + radius * sin, y - radius * cos)
        })
        .collect()
}

struct Pen {
    picture: Pixmap,
    at: Transform,
}

impl Pen {
    fn fill(&mut self, path: &Path, [r, g, b]: Rgb, alpha: u8) {
        let mut paint = Paint::default();
        paint.set_color_rgba8(r, g, b, alpha);
        self.picture
            .fill_path(path, &paint, FillRule::Winding, self.at, None);
    }

    fn stroke(&mut self, path: &Path, color: Rgb, width: f32) {
        self.stroke_with(path, color, 255, width);
    }

    fn stroke_with(&mut self, path: &Path, [r, g, b]: Rgb, alpha: u8, width: f32) {
        let mut paint = Paint::default();
        paint.set_color_rgba8(r, g, b, alpha);
        let stroke = Stroke {
            width,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Default::default()
        };
        self.picture
            .stroke_path(path, &paint, &stroke, self.at, None);
    }

    fn glow(&mut self, path: &Path, color: Rgb) {
        for width in [8., 5., 2.5] {
            self.stroke_with(path, color, 28, width);
        }
    }

    /// The bright button of the window.
    fn hover(&mut self, area: [f32; 4]) -> Option<()> {
        let path = bevel(area, 7.)?;
        self.glow(&path, PURPLE);
        let [_, y, _, height] = area;
        let stop = |at, [r, g, b]: Rgb| GradientStop::new(at, Color::from_rgba8(r, g, b, 255));
        let paint = Paint {
            shader: LinearGradient::new(
                Point::from_xy(0., y),
                Point::from_xy(0., y + height),
                vec![stop(0., [0xa9, 0x92, 0xff]), stop(1., PURPLE)],
                SpreadMode::Pad,
                Transform::identity(),
            )?,
            anti_alias: true,
            ..Default::default()
        };
        self.picture
            .fill_path(&path, &paint, FillRule::Winding, self.at, None);
        Some(())
    }

    /// Draws on a grid of 24 by 24.
    fn glyph(&mut self, glyph: Glyph, color: Rgb, selected: bool) -> Option<()> {
        let frame = |x, y, w, h| bevel([x, y, w, h], 2.5);
        let mut draw = |path: Path| self.stroke(&path, color, 2.);
        match glyph {
            Glyph::Mark => {
                let (frame_color, game) = if selected {
                    (INK, INK)
                } else {
                    (PURPLE, GREEN)
                };
                self.stroke(&frame(1., 4., 22., 16.)?, frame_color, 2.);
                self.fill(&bevel([8.5, 7.5, 7., 9.], 1.)?, game, 255);
                let sides = lines(&[
                    &[(4., 9.5), (6., 12.), (4., 14.5)],
                    &[(20., 9.5), (18., 12.), (20., 14.5)],
                ])?;
                self.stroke(&sides, if selected { INK } else { TEXT }, 1.5);
            }
            Glyph::Desktop => {
                draw(frame(2., 3., 20., 13.)?);
                draw(lines(&[
                    &[(12., 16.), (12., 20.)],
                    &[(8., 21.), (16., 21.)],
                ])?);
            }
            Glyph::Game => {
                draw(bevel([2., 6., 20., 12.], 4.)?);
                draw(lines(&[
                    &[(6., 12.), (10., 12.)],
                    &[(8., 10.), (8., 14.)],
                    &[(15., 13.5), (15., 13.6)],
                    &[(18., 10.5), (18., 10.6)],
                ])?);
            }
            Glyph::Keep => draw(lines(&[
                &[(3., 8.), (3., 4.), (7., 4.)],
                &[(17., 4.), (21., 4.), (21., 8.)],
                &[(21., 16.), (21., 20.), (17., 20.)],
                &[(7., 20.), (3., 20.), (3., 16.)],
                &[(9., 12.), (15., 12.)],
            ])?),
            Glyph::Loadout => draw(lines(&[
                &[(3., 6.), (12., 6.)],
                &[(16., 3.), (16., 9.)],
                &[(16., 6.), (21., 6.)],
                &[(3., 12.), (6., 12.)],
                &[(8., 9.), (8., 15.)],
                &[(10., 12.), (21., 12.)],
                &[(3., 18.), (14., 18.)],
                &[(16., 15.), (16., 21.)],
                &[(18., 18.), (21., 18.)],
            ])?),
            Glyph::Taskbar => {
                draw(frame(3., 3., 18., 18.)?);
                draw(lines(&[&[(3., 16.), (21., 16.)]])?);
            }
            Glyph::Icons => {
                for (x, y) in [(3., 3.), (14., 3.), (3., 14.), (14., 14.)] {
                    draw(bevel([x, y, 7., 7.], 1.)?);
                }
            }
            Glyph::Wallpaper => {
                draw(frame(3., 3., 18., 18.)?);
                draw(lines(&[
                    &[(4., 18.), (10., 12.), (14., 16.), (17., 13.), (21., 17.)],
                    &[(15.5, 8.), (15.5, 8.1)],
                ])?);
            }
            Glyph::Windows => {
                draw(frame(3., 9., 12., 12.)?);
                draw(lines(&[&[
                    (9., 5.),
                    (9., 3.),
                    (21., 3.),
                    (21., 15.),
                    (19., 15.),
                ]])?);
            }
            Glyph::Sound => {
                let mut cone = PathBuilder::new();
                cone.push_path(&lines(&[&[
                    (3., 9.),
                    (7., 9.),
                    (12., 4.5),
                    (12., 19.5),
                    (7., 15.),
                    (3., 15.),
                ]])?);
                cone.close();
                draw(cone.finish()?);
                draw(lines(&[
                    &arc(11., 12., 5.5, 50., 130.),
                    &arc(11., 12., 10., 45., 135.),
                ])?);
            }
            Glyph::Settings => {
                draw(PathBuilder::from_circle(12., 12., 3.)?);
                draw(PathBuilder::from_circle(12., 12., 7.)?);
                let teeth: Vec<[(f32, f32); 2]> = (0..8)
                    .map(|i| {
                        let (sin, cos) = (i as f32 * 45f32).to_radians().sin_cos();
                        [7.5, 10.].map(|r| (12. + r * sin, 12. - r * cos))
                    })
                    .collect();
                let teeth: Vec<&[(f32, f32)]> = teeth.iter().map(|t| t.as_slice()).collect();
                draw(lines(&teeth)?);
            }
            Glyph::Update => draw(lines(&[
                &[(12., 3.), (12., 15.)],
                &[(7., 10.), (12., 15.), (17., 10.)],
                &[(3., 16.), (3., 20.), (21., 20.), (21., 16.)],
            ])?),
            Glyph::Check => draw(lines(&[
                &arc(12., 12., 8.5, 75., 350.),
                &[(20.5, 4.), (20.5, 9.5), (15., 9.5)],
            ])?),
            Glyph::Quit => draw(lines(&[
                &[(12., 3.), (12., 12.)],
                &arc(12., 13., 8., 40., 320.),
            ])?),
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_look_survives_the_way_through_windows() {
        assert_eq!(Look::unpack(0), None);
        for (place, glyph) in Glyph::ALL.into_iter().enumerate() {
            for (toggle, group) in [(false, true), (true, false)] {
                let look = Look {
                    glyph: Some(glyph),
                    toggle,
                    group,
                };
                assert_eq!(Look::unpack(look.pack(place)), Some((place, look)));
            }
        }
        let plain = Look::default();
        assert_eq!(Look::unpack(plain.pack(3)), Some((3, plain)));
    }

    #[test]
    fn every_row_can_be_painted_at_every_scale() {
        for scale in [1., 1.25, 1.5, 2., 3.] {
            let [width, height] = [WIDTH, ROW].map(|side| (side as f32 * scale) as i32);
            for glyph in Glyph::ALL {
                for selected in [false, true] {
                    let look = Look {
                        glyph: Some(glyph),
                        toggle: true,
                        group: false,
                    };
                    let state = State {
                        selected,
                        ..State::default()
                    };
                    let row = picture(width, height, scale, Some(look), state, 90).unwrap();
                    // The glyph shows, and no pixel lets the desktop through.
                    let plain = picture(width, height, scale, Some(Look::default()), state, 90);
                    assert_ne!(row, plain.unwrap(), "{glyph:?}");
                    assert!(row.pixels().iter().all(|pixel| pixel.alpha() == 255));
                }
            }
        }
    }
}
