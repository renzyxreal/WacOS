use std::{ffi::c_void, sync::atomic::Ordering};
use comum::{*, windows::{core::*, Win32::{Foundation::*, Media::Audio::*, System::{Com::*, Threading::*, WinRT::RoGetActivationFactory}}}};
use crate::{modelo::*, paginas::*, network_panels::{Cache, Outcome, begin, footer, hint, work}, sistema as sys, w_comum as wc};

// Windows' per-app audio policy ABI, shared by the two supported interface IDs.
windows_core::imp::define_interface!(PolicyNew, PolicyVtbl, 0xab3d4648_e242_459f_b02f_541c70306324);
windows_core::imp::define_interface!(PolicyOld, PolicyVtbl, 0x2a59116d_6c4f_45e0_a74f_707e3fef9258);
#[repr(C)]
pub struct PolicyVtbl {
    base: IInspectable_Vtbl, unused: [usize;19],
    set: unsafe extern "system" fn(*mut c_void,u32,EDataFlow,ERole,*mut c_void)->HRESULT,
    get: unsafe extern "system" fn(*mut c_void,u32,EDataFlow,ERole,*mut HSTRING)->HRESULT,
}
enum Policy { New(PolicyNew), Old(PolicyOld) }
impl Policy {
    fn new() -> Result<Self> {
        let name=HSTRING::from("Windows.Media.Internal.AudioPolicyConfig");
        unsafe { RoGetActivationFactory::<PolicyNew>(&name).map(Self::New).or_else(|_|RoGetActivationFactory::<PolicyOld>(&name).map(Self::Old)) }
    }
    fn abi(&self) -> (*mut c_void,&PolicyVtbl) { match self {Self::New(p)=>(p.as_raw(),Interface::vtable(p)),Self::Old(p)=>(p.as_raw(),Interface::vtable(p))} }
    fn get(&self,pid:u32,flow:EDataFlow,role:ERole)->Result<HSTRING>{
        let (this,v)=self.abi();let mut value=HSTRING::new();
        let code=unsafe{(v.get)(this,pid,flow,role,&mut value)};
        if code==HRESULT(0x80070490u32 as i32){return Ok(HSTRING::new());}
        code.ok()?;Ok(value)
    }
    fn set(&self,pid:u32,flow:EDataFlow,role:ERole,value:&HSTRING)->Result<()> {
        let (this,v)=self.abi();
        unsafe{(v.set)(this,pid,flow,role,std::mem::transmute_copy(value)).ok()}
    }
}
const PREFIX:&str=r"\\?\SWD#MMDEVAPI#";
fn suffix(flow:EDataFlow)->&'static str {if flow==eRender{"#{e6327cad-dcec-4949-ae8a-991e976a79d2}"}else{"#{2eef81be-33fa-4800-9670-1cd474972c3f}"}}
fn pack(id:&str,flow:EDataFlow)->HSTRING {if id.is_empty(){HSTRING::new()}else{HSTRING::from(format!("{PREFIX}{id}{}",suffix(flow)))}}
fn unpack(value:&HSTRING,flow:EDataFlow)->String {
    let value=value.to_string();let mut text=value.as_str();
    if text.get(..PREFIX.len()).is_some_and(|p|p.eq_ignore_ascii_case(PREFIX)){text=&text[PREFIX.len()..];}
    let tail=suffix(flow);if text.len()>=tail.len() && text.get(text.len()-tail.len()..).is_some_and(|s|s.eq_ignore_ascii_case(tail)){text=&text[..text.len()-tail.len()];}
    text.into()
}
struct Process(HANDLE);
impl Drop for Process {fn drop(&mut self){unsafe{let _=CloseHandle(self.0);}}}
#[derive(Clone)]
struct Identity {pid:u32,born:u64,exe:String}
impl Identity {
    fn inspect(pid:u32)->Result<(Self,Process)> {unsafe{
        let process=Process(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION,false,pid)?);
        let (mut created,mut exited,mut kernel,mut user)=(FILETIME::default(),FILETIME::default(),FILETIME::default(),FILETIME::default());
        GetProcessTimes(process.0,&mut created,&mut exited,&mut kernel,&mut user)?;
        let mut path=[0u16;32768];let mut size=path.len() as u32;
        QueryFullProcessImageNameW(process.0,PROCESS_NAME_WIN32,PWSTR(path.as_mut_ptr()),&mut size)?;
        let born=((created.dwHighDateTime as u64)<<32)|created.dwLowDateTime as u64;
        Ok((Self{pid,born,exe:String::from_utf16_lossy(&path[..size as usize])},process))
    }}
    fn lock(&self)->Result<Process>{let (now,process)=Self::inspect(self.pid)?;if now.born!=self.born || !now.exe.eq_ignore_ascii_case(&self.exe){return Err(Error::from_hresult(HRESULT(0x80070490u32 as i32)));}Ok(process)}
}
#[derive(Clone,PartialEq)]
enum Route { Device(String), Mixed, Unavailable }
#[derive(Clone)]
struct App {name:String,members:Vec<Identity>,output:Route,input:Route,error:String}
#[derive(Clone)]
struct Snapshot {apps:Vec<App>,outputs:Vec<sys::AudioDev>,inputs:Vec<sys::AudioDev>}
static CACHE:Cache<Snapshot>=Cache::new();
fn sessions()->Result<Vec<Identity>> {unsafe{
    let en:IMMDeviceEnumerator=CoCreateInstance(&MMDeviceEnumerator,None,CLSCTX_ALL)?;
    let devices=en.EnumAudioEndpoints(eAll,DEVICE_STATE_ACTIVE)?;let mut result=Vec::new();
    for i in 0..devices.GetCount()? {
        let Ok(device)=devices.Item(i)else{continue};
        let Ok(manager)=device.Activate::<IAudioSessionManager2>(CLSCTX_ALL,None) else{continue};
        let Ok(sessions)=manager.GetSessionEnumerator()else{continue};
        for n in 0..sessions.GetCount()? {
            let Ok(s)=sessions.GetSession(n).and_then(|s|s.cast::<IAudioSessionControl2>())else{continue};
            if s.GetState().map(|s|s==AudioSessionStateExpired).unwrap_or(true) || s.IsSystemSoundsSession()==S_OK{continue;}
            let Ok(pid)=s.GetProcessId()else{continue};if pid==0 || result.iter().any(|p:&Identity|p.pid==pid){continue;}
            if let Ok((identity,_))=Identity::inspect(pid){result.push(identity);}
        }
    }
    Ok(result)
}}
const ROLES:[ERole;3]=[eConsole,eMultimedia,eCommunications];
fn route(policy:&Policy,members:&[Identity],flow:EDataFlow)->Result<Route>{
    let mut values=Vec::new();
    for member in members {for role in ROLES {values.push(unpack(&policy.get(member.pid,flow,role)?,flow));}}
    Ok(if values.iter().all(|id|Some(id)==values.first()){Route::Device(values.first().cloned().unwrap_or_default())}else{Route::Mixed})
}
fn read_snapshot()->Outcome<Snapshot>{(||->Result<_>{
    let policy=Policy::new()?;let mut apps:Vec<App>=Vec::new();
    for member in sessions()? {
        if let Some(app)=apps.iter_mut().find(|a|a.members[0].exe.eq_ignore_ascii_case(&member.exe)){app.members.push(member);}
        else{apps.push(App{name:wc::nome_exe(&member.exe),members:vec![member],output:Route::Unavailable,input:Route::Unavailable,error:String::new()});}
    }
    for app in &mut apps {
        match route(&policy,&app.members,eRender){Ok(r)=>app.output=r,Err(e)=>app.error=e.to_string()}
        match route(&policy,&app.members,eCapture){Ok(r)=>app.input=r,Err(e)=>app.error=e.to_string()}
    }
    apps.sort_by_key(|a|a.name.to_lowercase());
    Ok(Snapshot{apps,outputs:sys::audio_devices(true),inputs:sys::audio_devices(false)})
})().map_err(|e|e.to_string())}
fn apply(app:&App,flow:EDataFlow,id:&str)->Outcome<()> {
    (||->Result<()>{unsafe{
        let _guards:Vec<Process>=app.members.iter().map(Identity::lock).collect::<Result<_>>()?;
        if !id.is_empty(){
            let en:IMMDeviceEnumerator=CoCreateInstance(&MMDeviceEnumerator,None,CLSCTX_ALL)?;
            let d=en.GetDevice(pc(&wz(id)))?;
            if d.GetState()?!=DEVICE_STATE_ACTIVE || d.cast::<IMMEndpoint>()?.GetDataFlow()?!=flow{return Err(Error::from_hresult(HRESULT(0x80070490u32 as i32)));}
        }
        let policy=Policy::new()?;let mut previous=Vec::new();
        for member in &app.members{for role in ROLES{previous.push((member.pid,role,policy.get(member.pid,flow,role)?));}}
        let value=pack(id,flow);
        for (index,(pid,role,_)) in previous.iter().enumerate(){
            if let Err(error)=policy.set(*pid,flow,*role,&value){
                let mut failed=false;for(pid,role,old)in previous[..=index].iter().rev(){failed|=policy.set(*pid,flow,*role,old).is_err();}
                return Err(if failed{Error::new(error.code(),"Could not restore previous app audio routes.")}else{error});
            }
        }
        Ok(())
    }})().map_err(|e|e.to_string())
}
fn picker(app:&App,flow:EDataFlow,devices:&[sys::AudioDev],route:&Route)->Row {
    let mut options=vec![tr("Padrão do sistema")];options.extend(devices.iter().map(|d|d.name.clone()));
    let index=match route{
        Route::Device(id)if id.is_empty()=>0,
        Route::Device(id)=>devices.iter().position(|d|d.id.eq_ignore_ascii_case(id)).map(|i|i+1).unwrap_or_else(||{options.push(tr("Dispositivo salvo indisponível"));options.len()-1}),
        Route::Mixed=>{options.push(tr("Dispositivos diferentes"));options.len()-1},
        Route::Unavailable=>{options.push(tr("Indisponível"));options.len()-1},
    } as i32;
    let (app,devices)=(app.clone(),devices.to_vec());
    let mut row=popup_v(if flow==eRender{"Saída"}else{"Entrada"},options,move||index,move|i|{
        let id=if i==0{String::new()}else if let Some(d)=devices.get(i.saturating_sub(1) as usize){d.id.clone()}else{return};
        let app=app.clone();work(&CACHE,read_snapshot,move||apply(&app,flow,&id));
    });
    row.literal_value=true;row.enabled=!CACHE.busy.load(Ordering::SeqCst) && !matches!(route,Route::Unavailable);row
}
pub fn page()->Page{
    begin(&CACHE,read_snapshot);let mut p=Page::default();
    if let Some(data)=CACHE.value.lock().unwrap().clone(){
        if data.apps.is_empty(){p.groups.push(g0(vec![hint("Abra um aplicativo que use áudio para escolher seus dispositivos.")]));}
        for app in data.apps{
            let mut rows=vec![picker(&app,eRender,&data.outputs,&app.output),picker(&app,eCapture,&data.inputs,&app.input)];
            if !app.error.is_empty(){rows.push(hint(&app.error));}
            p.groups.push(g(rows,&app.name,""));
        }
        p.groups.push(g0(vec![hint("Alguns aplicativos precisam reiniciar o áudio para usar o novo dispositivo.")]));
    }
    footer(&mut p,&CACHE,read_snapshot);p
}
pub fn prepare_capture(id:&str){if id=="appaudio"{match read_snapshot(){Ok(data)=>*CACHE.value.lock().unwrap()=Some(data),Err(e)=>*CACHE.error.lock().unwrap()=e}}}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn endpoint_ids_round_trip(){for flow in[eRender,eCapture]{let id="{0.0.0.00000000}.{12345678-1234-1234-1234-123456789abc}";assert_eq!(unpack(&pack(id,flow),flow),id);assert_eq!(unpack(&pack("",flow),flow),"");}}
    #[test]fn unicode_device_id_does_not_panic(){let text="🎧".repeat(12);assert_eq!(unpack(&HSTRING::from(&text),eRender),text);}
    #[test]#[ignore="changes only this silent test runner's preferences and restores every role"]
    fn own_process_routes_round_trip(){
        struct Restore{policy:Policy,pid:u32,flow:EDataFlow,old:Vec<(ERole,HSTRING)>}
        impl Drop for Restore{fn drop(&mut self){for(role,id)in &self.old{let _=self.policy.set(self.pid,self.flow,*role,id);}}}
        let initialized=unsafe{comum::windows::Win32::System::WinRT::RoInitialize(comum::windows::Win32::System::WinRT::RO_INIT_MULTITHREADED).is_ok()};
        let result=(||->Result<()>{unsafe{
            let en:IMMDeviceEnumerator=CoCreateInstance(&MMDeviceEnumerator,None,CLSCTX_ALL)?;
            let device=en.GetDefaultAudioEndpoint(eRender,eConsole)?;
            let client:IAudioClient=device.Activate(CLSCTX_ALL,None)?;
            let format=client.GetMixFormat()?;let guid=CoCreateGuid()?;
            let initialized=client.Initialize(AUDCLNT_SHAREMODE_SHARED,AUDCLNT_STREAMFLAGS_NOPERSIST,1_000_000,0,format,Some(&guid));
            CoTaskMemFree(Some(format.cast()));initialized?;
            let (identity,_guard)=Identity::inspect(GetCurrentProcessId())?;
            let app=App{name:"silent test".into(),members:vec![identity.clone()],output:Route::Unavailable,input:Route::Unavailable,error:String::new()};
            for flow in[eRender,eCapture]{
                let Some(device)=sys::audio_devices(flow==eRender).into_iter().find(|d|d.is_default)else{continue};
                let policy=Policy::new()?;let old=ROLES.into_iter().map(|role|policy.get(identity.pid,flow,role).map(|id|(role,id))).collect::<Result<Vec<_>>>()?;
                let restore=Restore{policy,pid:identity.pid,flow,old};
                apply(&app,flow,&device.id).map_err(|e|Error::new(HRESULT(0x80004005u32 as i32),&e))?;
                for role in ROLES{assert!(unpack(&restore.policy.get(identity.pid,flow,role)?,flow).eq_ignore_ascii_case(&device.id));}
                for(role,id)in &restore.old{restore.policy.set(identity.pid,flow,*role,id)?;}
                for(role,id)in &restore.old{assert_eq!(restore.policy.get(identity.pid,flow,*role)?.to_string(),id.to_string());}
            }
            Ok(())
        }})();
        if initialized{unsafe{comum::windows::Win32::System::WinRT::RoUninitialize();}}
        result.unwrap();
    }
    #[test]#[ignore="reads real audio endpoints, sessions and app preferences without changing routes"]
    fn read_system(){let init=unsafe{comum::windows::Win32::System::WinRT::RoInitialize(comum::windows::Win32::System::WinRT::RO_INIT_MULTITHREADED).is_ok()};let data=read_snapshot().unwrap();println!("Apps: {}, outputs: {}, inputs: {}",data.apps.len(),data.outputs.len(),data.inputs.len());for app in &data.apps{assert!(app.error.is_empty(),"{}: {}",app.name,app.error);}if init{unsafe{comum::windows::Win32::System::WinRT::RoUninitialize();}}}
}
