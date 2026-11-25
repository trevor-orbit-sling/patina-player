use crate::{Context, View, model};
use pp_app::{player::Status, prefs::Transcode};
use pp_ui::{Connection, MainWindow, QualityFormat, Shell, StreamDefaults};
use slint::{ComponentHandle, Model};

fn paint_choice(g: &StreamDefaults, choice: Transcode) {
    let rate = choice.max_bit_rate.unwrap_or(192);
    let mut rates = vec![96, 128, 192, 256, 320, rate];
    rates.sort_unstable();
    rates.dedup();
    g.set_rate(rate as i32);
    g.set_index(rates.iter().position(|&r| r == rate).unwrap_or(2) as i32);
    g.set_rates(model(
        rates.into_iter().map(|r| r.to_string().into()).collect(),
    ));
    g.set_format(choice.format.unwrap_or_default().into());
}
fn selection(view: &View, id: String, choice: Transcode) {
    view.update(move |ui| {
        let g = ui.global::<StreamDefaults>();
        if g.get_server().as_str() == id {
            paint_choice(&g, choice);
        }
    });
}
pub fn install(ui: &MainWindow, ctx: &Context) {
    let g = ui.global::<StreamDefaults>();
    let c = ctx.clone();
    let weak = ui.as_weak();
    g.on_load(move |id,force|{
        let Some(ui)=weak.upgrade() else{return;};
        let g=ui.global::<StreamDefaults>();
        let generation=g.get_generation().wrapping_add(1);
        g.set_generation(generation);
        g.set_server(id.clone());g.set_checking(true);g.set_preferred(Default::default());g.set_note(Default::default());g.set_retryable(false);
        g.set_source("The file exactly as it is on the server.".into());
        let id=id.to_string();
        c.submit(move |app,view|async move{
            let choice=app.prefs().get().transcode.remove(&id).unwrap_or_default();
            selection(&view,id.clone(),choice);
            tokio::spawn(async move{
                let active=app.server().list().iter().any(|s|s.id==id && s.active);
                let current=app.player().state().current.filter(|_|active);
                let offers=app.player().quality_formats(id,force).await;
                let source=if let Some(row)=&current {app.player().quality_source(row.track.id.clone()).await.ok().flatten()}else{None};
                view.update(move |ui|{
                    let g=ui.global::<StreamDefaults>();
                    if g.get_generation()!=generation{return;}
                    let mut choices=Vec::new();
                    for (id,label) in [("opus","Opus"),("mp3","MP3"),("aac","AAC")]{
                        let offer=offers.as_ref().ok().and_then(|v|v.as_ref()).and_then(|o|o.formats.iter().find(|f|f.format==id));
                        choices.push(QualityFormat{id:id.into(),label:label.into(),available:offer.is_none_or(|f|f.available),reason:offer.and_then(|f|f.reason.as_deref()).unwrap_or("").into()});
                    }
                    g.set_retryable(offers.is_err() || (active && choices.iter().all(|f|!f.available)));
                    let note=match offers{Err(e)=>format!("Couldn’t check server formats. {}",e.message),Ok(None)=>"Formats are checked while this server is in use.".into(),Ok(Some(_))=>"Formats checked against this server. Bitrate steps are Patina’s own list.".into()};
                    if let Some(s)=source && current.as_ref().is_some_and(|r|ui.global::<pp_ui::Playback>().get_queue_id().as_str()==r.queue_id){
                        let parts=[s.suffix.map(|s|s.to_uppercase()),s.bit_depth.map(|n|format!("{n}-bit")),s.sample_rate.map(|n|format!("{} kHz",n as f64/1000.)),s.bit_rate_kbps.map(|n|format!("{n} kbps")),s.lossless.then(||"Lossless".into())];
                        g.set_source(parts.into_iter().flatten().collect::<Vec<_>>().join(" · ").into());
                    }
                    g.set_note(note.into());g.set_preferred(choices.iter().find(|f|f.available).map(|f|f.id.clone()).unwrap_or_default());
                    g.set_formats(model(choices));g.set_checking(false);
                });
            });
            Ok(())
        });
    });
    let c = ctx.clone();
    let weak = ui.as_weak();
    g.on_choose(move |id, format, rate| {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        let g = ui.global::<StreamDefaults>();
        if g.get_checking()
            || (!format.is_empty()
                && !g
                    .get_formats()
                    .iter()
                    .any(|f| f.id == format && f.available))
        {
            return;
        }
        let active = ui.global::<Connection>().get_active_id() == id;
        let (id, format) = (id.to_string(), format.to_string());
        let choice = Transcode {
            format: (!format.is_empty()).then_some(format),
            max_bit_rate: (rate > 0).then_some(rate as u32),
        };
        c.submit(move |app, view| async move {
            if !app.server().list().iter().any(|s| s.id == id) {
                return Ok(());
            }
            let mut p = app.prefs().get();
            if p.transcode.get(&id).cloned().unwrap_or_default() == choice {
                return Ok(());
            }
            let state = app.player().state();
            p.transcode.insert(id.clone(), choice.clone());
            app.prefs().set(p).await?;
            selection(&view, id, choice);
            if active
                && state.status != Status::Stopped
                && let Some(row) = state.current
            {
                view.update(move |ui| {
                    ui.global::<StreamDefaults>()
                        .set_pending_id(row.queue_id.into())
                });
            }
            Ok(())
        });
    });
    let c = ctx.clone();
    let weak = ui.as_weak();
    g.on_apply(move |id| {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        ui.global::<StreamDefaults>().set_applying(true);
        let id = id.to_string();
        c.submit(move |app, view| async move {
            let result = app.player().apply_quality(id).await;
            let ok = result.is_ok();
            view.update(move |ui| {
                let g = ui.global::<StreamDefaults>();
                g.set_applying(false);
                if ok {
                    g.set_pending_id(Default::default());
                    ui.global::<Shell>()
                        .set_notice("Switched this song to the new quality.".into());
                }
            });
            result.map(drop)
        });
    });
}
