use std::{sync::{OnceLock, atomic::Ordering}, rc::Rc};
use comum::*;
use win_nightlight_lib::{Nightlight, Settings, State, Schedule, ScheduleMode, TimeOfDay, ColorTemperature};
use crate::{modelo::*, paginas::*, network_panels::{Cache, Outcome, begin, footer, hint, work}};

static ENGINE:OnceLock<Nightlight>=OnceLock::new();
fn engine()->&'static Nightlight{ENGINE.get_or_init(Nightlight::new)}
#[derive(Clone)]struct Snapshot{settings:Settings,state:Option<State>}
static CACHE:Cache<Snapshot>=Cache::new();
// Windows can leave a metadata-only record until the first configuration.
const EMPTY_STATE:&[u8]=&[0x43,0x42,1,0,0x0a,2,1,0,0x2a,0x2a,0,0,0];
const DEFAULT_STATE:&[u8]=&[0x43,0x42,1,0,0x0a,2,1,0,0x2a,6,0,0x2a,0x2b,0x0e,5,0x43,0x42,1,0,0,0,0,0];
fn state()->Outcome<Option<State>>{
    match engine().read_state(){Ok(s)=>Ok(Some(s)),Err(e)=>{
        if crate::w_comum::binary(comum::windows::Win32::System::Registry::HKEY_CURRENT_USER,win_nightlight_lib::STATE_KEY_PATH,"Data").as_deref()==Some(EMPTY_STATE){Ok(None)}else{Err(e.to_string())}
    }}
}
fn initialize()->Outcome<()>{
    if state()?.is_some(){return Ok(());}
    let state=State::from_bytes(DEFAULT_STATE).map_err(|e|e.to_string())?;
    engine().write_state(&state).map_err(|e|e.to_string())
}
fn configure()->Outcome<()>{
    initialize()?;
    if engine().read_settings().map_err(|e|e.to_string())?.color_temperature().is_none(){engine().set_color_temperature(ColorTemperature::new(4500).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;}
    Ok(())
}
fn read_snapshot()->Outcome<Snapshot>{Ok(Snapshot{settings:engine().read_settings().map_err(|e|e.to_string())?,state:state()?})}
pub fn active()->Option<bool>{state().ok().flatten().filter(State::is_usable).map(|s|s.is_active())}
pub fn set_active(on:bool)->bool{if crate::modo_foto(){return false;}initialize().is_ok()&&engine().read_state().map(|s|s.is_usable()).unwrap_or(false)&&engine().set_active(on).is_ok()}
fn change(action:impl FnOnce(&Nightlight)->Outcome<()>+Send+'static){
    work(&CACHE,read_snapshot,move||{if !engine().read_state().map_err(|e|e.to_string())?.is_usable(){return Err(tr("Night Shift indisponível neste dispositivo."));}action(engine())});
}
fn schedule(index:i32,settings:&Settings)->Outcome<Schedule>{
    Ok(match index{
        0=>Schedule::Off,
        1=>{if settings.sunrise()==settings.sunset(){return Err(tr("O Windows ainda não calculou o nascer e o pôr do sol. Use horários personalizados."));}Schedule::SunsetToSunrise},
        2=>{let(start,end)=if settings.schedule_start()==settings.schedule_end(){(TimeOfDay::new(21,0).unwrap(),TimeOfDay::new(7,0).unwrap())}else{(settings.schedule_start(),settings.schedule_end())};Schedule::SetHours{start:Some(start),end:Some(end)}},
        _=>return Err(tr("Horário inválido.")),
    })
}
fn edit_time(start:bool){
    let Some(snapshot)=CACHE.value.lock().unwrap().clone()else{return};
    let time=if start{snapshot.settings.schedule_start()}else{snapshot.settings.schedule_end()};
    crate::ask_text(&tr(if start{"Ativar às"}else{"Desativar às"}),&tr("Horário local no formato HH:MM."),"OK",false,Rc::new(move|text|{
        let time=match text.trim().parse::<TimeOfDay>(){Ok(t)=>t,Err(_)=>{*CACHE.error.lock().unwrap()=tr("Horário inválido.");crate::rebuild();return}};
        change(move|engine|{
            let settings=engine.read_settings().map_err(|e|e.to_string())?;
            if time==if start{settings.schedule_end()}else{settings.schedule_start()}{return Err(tr("Os horários de início e fim devem ser diferentes."));}
            engine.update_settings(|s|s.set_schedule(Schedule::SetHours{start:start.then_some(time),end:(!start).then_some(time)})).map(|_|()).map_err(|e|e.to_string())
        });
    }),&time.to_string());
}
fn temperature(kelvin:u16){
    change(move|engine|{let value=ColorTemperature::new(kelvin).map_err(|e|e.to_string())?;engine.apply_color_temperature(value).map(|_|()).map_err(|e|e.to_string())});
}
pub fn page()->Page{
    begin(&CACHE,read_snapshot);let mut p=Page::default();
    if let Some(data)=CACHE.value.lock().unwrap().clone(){
        if data.state.is_none(){p.groups.push(g0(vec![hint("Night Shift ainda não foi configurado."),button("Night Shift","Configurar…",||work(&CACHE,read_snapshot,configure),"")]));}
        else if !data.state.as_ref().unwrap().is_usable(){p.groups.push(g0(vec![hint("Night Shift indisponível neste dispositivo.")]));}
        else{
            p.groups.push(g0(vec![toggle("Night Shift",move||data.state.as_ref().unwrap().is_active(),|on|change(move|e|e.set_active(on).map(|_|()).map_err(|e|e.to_string())),"Cores mais quentes na tela para diminuir a luz azul à noite.")]));
            let mut rows=Vec::new();
            if let Some(k)=data.settings.color_temperature().filter(|k|(1200..=6500).contains(k)){
                let strength=6500-k as u16;
                let mut row=slider("Intensidade",0.0,5300.0,move||strength as f32,|value|temperature(6500-value.round().clamp(0.0,5300.0) as u16),"","");
                row.slider_readout=Some(Rc::new(|value|format!("{} K",6500-value.round().clamp(0.0,5300.0) as u16)));
                rows.push(row);
            }else{rows.push(button("Temperatura da cor","Definir…",||{
                crate::ask_text(&tr("Temperatura da cor"),&tr("De 1200 a 6500 kelvin."),"OK",false,Rc::new(|text|{
                    match text.trim().parse::<u16>().ok().filter(|k|(1200..=6500).contains(k)){Some(k)=>temperature(k),None=>{*CACHE.error.lock().unwrap()=tr("Temperatura inválida.");crate::rebuild();}}
                }),"");
            },"Padrão do Windows"));}
            let index=match data.settings.mode(){ScheduleMode::Off=>0,ScheduleMode::SunsetToSunrise=>1,ScheduleMode::SetHours=>2};
            rows.push(popup("Programação",&["Desativada","Do pôr ao nascer do sol","Horários personalizados"],move||index,|index|change(move|e|{
                let settings=e.read_settings().map_err(|e|e.to_string())?;let mode=schedule(index,&settings)?;
                e.update_settings(|s|s.set_schedule(mode)).map(|_|()).map_err(|e|e.to_string())
            })));
            if index==2{rows.push(button("Ativar às","Editar…",||edit_time(true),&data.settings.schedule_start().to_string()));rows.push(button("Desativar às","Editar…",||edit_time(false),&data.settings.schedule_end().to_string()));}
            if index==1{rows.push(value_s("Pôr do sol",&data.settings.sunset().to_string()));rows.push(value_s("Nascer do sol",&data.settings.sunrise().to_string()));}
            p.groups.push(g0(rows));
        }
    }
    if CACHE.busy.load(Ordering::SeqCst){for group in &mut p.groups{for row in &mut group.rows{row.enabled=false;}}}
    footer(&mut p,&CACHE,read_snapshot);p
}
pub fn prepare_capture(id:&str){if id=="nightshift"{match read_snapshot(){Ok(data)=>*CACHE.value.lock().unwrap()=Some(data),Err(e)=>*CACHE.error.lock().unwrap()=e}}}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn time_validation(){assert!("23:59".parse::<TimeOfDay>().is_ok());assert!("24:00".parse::<TimeOfDay>().is_err());assert!("19:60".parse::<TimeOfDay>().is_err());assert!(TimeOfDay::new(1,0).unwrap().is_within(TimeOfDay::new(21,0).unwrap(),TimeOfDay::new(7,0).unwrap()));}
    #[test]fn default_state_is_off(){let state=State::from_bytes(DEFAULT_STATE).unwrap();assert!(!state.is_active());assert!(state.is_usable());}
    #[test]fn rejects_malformed_settings(){assert!(Settings::from_bytes(&[0x43,0x42,1,0]).is_err());}
    #[test]#[ignore="reads and edits snapshots in memory; does not write display settings"]
    fn settings_round_trip(){
        let before=read_snapshot().unwrap();let mut settings=before.settings.clone();
        settings.set_schedule(Schedule::SetHours{start:Some("22:15".parse().unwrap()),end:Some("06:45".parse().unwrap())});settings.set_color_temperature(ColorTemperature::new(3400).unwrap());
        let decoded=Settings::from_bytes(&settings.to_bytes().unwrap()).unwrap();assert_eq!(decoded,settings);assert_eq!(decoded.schedule_start().to_string(),"22:15");
        assert_eq!(decoded.mode(),ScheduleMode::SetHours);assert_eq!(decoded.color_temperature(),Some(3400));
        assert_eq!(engine().read_settings().unwrap(),before.settings);assert_eq!(state().unwrap(),before.state);
    }
}
