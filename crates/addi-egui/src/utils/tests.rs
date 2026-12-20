use std::num::NonZeroUsize;

use egui::{CentralPanel, Context, RawInput, Rect, ScrollArea, pos2, vec2};
use egui_taffy::{TuiBuilderLogic, taffy, tui};
use taffy::prelude::*;

use super::*;

#[test]
fn fill_texture_reloads_when_the_egui_context_is_replaced() {
    let mut fill = FillTexture::new(Color32::from_rgb(0x3d, 0xb9, 0xff));
    let first = Context::default();
    let first_id = fill.id(&first);

    assert_eq!(fill.id(&first), first_id);
    assert_eq!(
        texture_name(&first, first_id).as_deref(),
        Some(FILL_TEXTURE_NAME)
    );

    drop(first);

    let second = Context::default();
    let second_id = fill.id(&second);

    assert_eq!(
        texture_name(&second, second_id).as_deref(),
        Some(FILL_TEXTURE_NAME)
    );
}

fn texture_name(ctx: &Context, id: TextureId) -> Option<String> {
    ctx.tex_manager()
        .read()
        .meta(id)
        .map(|meta| meta.name.clone())
}

fn run_detail_frame(ctx: &Context, height: f32, unbounded: bool) {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, height))),
        ..Default::default()
    };

    ctx.run_ui(input, |ui| {
        CentralPanel::default().show(ui, |ui| {
            ScrollArea::vertical()
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    let paint = |ui: &mut egui::Ui| {
                        tui(ui, ui.scope_id().with("resize_grid"))
                            .style(taffy::Style {
                                display: taffy::Display::Grid,
                                grid_template_columns: vec![auto(); 2],
                                gap: Size {
                                    width: length(16.0),
                                    height: length(8.0),
                                },
                                ..Default::default()
                            })
                            .show(|tui| {
                                tui.label("Delay");
                                tui.label("10 ms");
                                tui.label("Attack");
                                tui.label("20 ms");
                            });
                    };

                    if unbounded {
                        with_unbounded_height(ui, paint);
                    } else {
                        paint(ui);
                    }
                });
        });
    })
    .drop_without_applying_deltas();
}

fn settle(ctx: &Context, unbounded: bool) {
    for _ in 0..8 {
        run_detail_frame(ctx, 400.0, unbounded);
    }
}

fn multipass_in_row(ctx: &Context) -> usize {
    ctx.viewport(|vp| vp.num_multipass_in_row)
}

#[test]
fn taffy_discards_when_scroll_viewport_height_changes() {
    let ctx = Context::default();
    ctx.options_mut(|options| {
        options.max_passes = NonZeroUsize::new(4).unwrap();
    });

    settle(&ctx, false);

    for height in [380.0, 360.0, 340.0, 320.0] {
        run_detail_frame(&ctx, height, false);
    }

    assert!(
        multipass_in_row(&ctx) >= 3,
        "viewport height changes should keep requesting discard, got {}",
        multipass_in_row(&ctx)
    );
}

#[test]
fn unbounded_height_stops_taffy_discard_on_viewport_resize() {
    let ctx = Context::default();
    ctx.options_mut(|options| {
        options.max_passes = NonZeroUsize::new(4).unwrap();
    });

    settle(&ctx, true);

    for height in [380.0, 360.0, 340.0, 320.0] {
        run_detail_frame(&ctx, height, true);
        assert_eq!(
            multipass_in_row(&ctx),
            0,
            "unbounded taffy height should not discard when the viewport height changes"
        );
    }
}
