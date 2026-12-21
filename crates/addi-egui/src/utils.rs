use std::sync::{Arc, Weak};

use egui::{
    Color32, ColorImage, Context, FontFamily, FontId, Order, Response, RichText, TextureHandle,
    TextureId, TextureOptions, Ui,
    ecolor::Hsva,
    epaint::{TextureManager, mutex::RwLock},
};

pub const fn hsva(h: f32, s: f32, v: f32, a: f32) -> Hsva {
    Hsva { h, s, v, a }
}

/// Slightly blue-tinted gray, near the default label brightness.
const FIELD_LABEL_COLOR: Hsva = hsva(0.08, 0.25, 0.35, 1.0);

/// Field name in a module detail panel: bold, with a slight blue tint.
pub(crate) fn field_label(text: &str) -> RichText {
    RichText::new(text)
        .font(FontId::new(12.0, FontFamily::Name("Bold".into())))
        .color(Color32::from(FIELD_LABEL_COLOR))
}

/// True if a click hit a nested popup/menu layer above `response`.
///
/// Slider context menus and the enter-value overlay live on a separate
/// `Order::Foreground` layer, so `CloseOnClickOutside` would otherwise
/// treat them as outside clicks.
fn clicked_nested_popup(response: &Response) -> bool {
    let ctx = &response.ctx;
    let Some(pos) = ctx.input(|i| i.pointer.interact_pos()) else {
        return false;
    };
    ctx.layer_id_at(pos)
        .is_some_and(|layer| layer != response.layer_id && layer.order >= Order::Foreground)
}

pub fn popup_should_close(response: &Response) -> bool {
    response.should_close() && !clicked_nested_popup(response)
}

/// Lay out min-content UI with an unbounded available height.
///
/// `egui_taffy` records `available_rect_before_wrap` and calls `request_discard`
/// whenever that size changes. The module detail panel sits in a vertical scroll
/// area whose available height is the viewport, so resizing the panel would
/// otherwise discard every frame.
pub(crate) fn with_unbounded_height<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.scope(|ui| {
        ui.set_max_height(f32::INFINITY);
        add(ui)
    })
    .inner
}

const FILL_TOP_ALPHA: u8 = 0x47;
const FILL_BOTTOM_ALPHA: u8 = 0x28;
const FILL_TEXTURE_NAME: &str = "plot-fill";

/// Cached 1×2 plot gradient. V 0.25 and 0.75 sit on the texel centers.
pub(crate) struct FillTexture {
    color: Color32,
    alpha: [u8; 2],
    texture: Option<CachedTexture>,
}

struct CachedTexture {
    manager: Weak<RwLock<TextureManager>>,
    handle: TextureHandle,
}

impl FillTexture {
    pub(crate) fn new(color: Color32) -> Self {
        Self::with_alpha_range(color, FILL_TOP_ALPHA, FILL_BOTTOM_ALPHA)
    }

    /// `top` is the curve edge; `bottom` is the baseline.
    pub(crate) fn with_alpha_range(color: Color32, top: u8, bottom: u8) -> Self {
        Self {
            color,
            alpha: [top, bottom],
            texture: None,
        }
    }

    pub(crate) fn id(&mut self, ctx: &Context) -> TextureId {
        let manager = ctx.tex_manager();

        if let Some(texture) = &self.texture
            && texture
                .manager
                .upgrade()
                .is_some_and(|cached| Arc::ptr_eq(&cached, &manager))
        {
            return texture.handle.id();
        }

        let handle = ctx.load_texture(
            FILL_TEXTURE_NAME,
            ColorImage::new(
                [1, 2],
                vec![
                    with_alpha(self.color, self.alpha[0]),
                    with_alpha(self.color, self.alpha[1]),
                ],
            ),
            TextureOptions::LINEAR,
        );
        let id = handle.id();

        self.texture = Some(CachedTexture {
            manager: Arc::downgrade(&manager),
            handle,
        });
        id
    }
}

fn with_alpha(color: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

#[macro_export]
macro_rules! show_modal {
    ($self:ident, $state:ident, $func:ident, $synth:ident, $ui:ident) => {
        if let Some(mut state) = $self.$state.take()
            && $self.$func($synth, $ui, &mut state)
        {
            $self.$state.replace(state);
        }
    };
}

#[cfg(test)]
mod tests;
