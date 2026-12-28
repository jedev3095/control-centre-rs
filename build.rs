use std::ffi::{c_void, CString};
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=src/shaders.hlsl");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_manifest_file("app.manifest");
        res.set("ProductName", "Control Centre");
        res.set("FileDescription", "An iOS-style control centre for Windows");
        res.set("LegalCopyright", "Copyright (c) 2026 jedev3095, MIT licence");
        res.set("CompanyName", "jedev3095");
        res.compile().expect("failed to compile Windows resources");

        compile_hlsl_shaders();
    }
}

#[repr(C)]
struct ID3DBlobVtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    get_buffer_pointer: unsafe extern "system" fn(*mut c_void) -> *const u8,
    get_buffer_size: unsafe extern "system" fn(*mut c_void) -> usize,
}

#[repr(C)]
struct ID3DBlob {
    vtbl: *const ID3DBlobVtbl,
}

#[link(name = "kernel32")]
extern "system" {
    fn LoadLibraryA(name: *const u8) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
}

type FnD3DCompile = unsafe extern "system" fn(
    src_data: *const u8,
    src_data_size: usize,
    source_name: *const u8,
    defines: *const c_void,
    include: *const c_void,
    entry_point: *const u8,
    target: *const u8,
    flags1: u32,
    flags2: u32,
    code: *mut *mut ID3DBlob,
    error_msgs: *mut *mut ID3DBlob,
) -> i32;

fn compile_hlsl_shaders() {
    let hlsl = std::fs::read("src/shaders.hlsl").expect("read src/shaders.hlsl");
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));

    unsafe {
        let dll = LoadLibraryA(b"d3dcompiler_47.dll\0".as_ptr());
        assert!(!dll.is_null(), "failed to load d3dcompiler_47.dll");
        let proc = GetProcAddress(dll, b"D3DCompile\0".as_ptr());
        assert!(!proc.is_null(), "failed to find D3DCompile");
        let d3d_compile: FnD3DCompile = std::mem::transmute(proc);

        let shaders = [
            ("Full", "vs_4_0", "full.vs.dxbc"),
            ("Downsample4x", "ps_4_0", "downsample4x.ps.dxbc"),
            ("Blur", "ps_4_0", "blur.ps.dxbc"),
            ("Background", "ps_4_0", "background.ps.dxbc"),
            ("Glass", "ps_4_0", "glass.ps.dxbc"),
            ("BlitUi", "ps_4_0", "blit_ui.ps.dxbc"),
            ("Diff", "ps_4_0", "diff.ps.dxbc"),
            ("BlankCheck", "ps_4_0", "blank_check.ps.dxbc"),
        ];

        let src_name = CString::new("glass.hlsl").unwrap();
        // D3DCOMPILE_OPTIMIZATION_LEVEL3 = (1 << 15)
        const OPT_L3: u32 = 1 << 15;

        for (entry, profile, filename) in shaders {
            let entry_c = CString::new(entry).unwrap();
            let profile_c = CString::new(profile).unwrap();
            let mut code: *mut ID3DBlob = std::ptr::null_mut();
            let mut errors: *mut ID3DBlob = std::ptr::null_mut();

            let hr = d3d_compile(
                hlsl.as_ptr(),
                hlsl.len(),
                src_name.as_ptr() as *const u8,
                std::ptr::null(),
                std::ptr::null(),
                entry_c.as_ptr() as *const u8,
                profile_c.as_ptr() as *const u8,
                OPT_L3,
                0,
                &mut code,
                &mut errors,
            );

            if hr < 0 {
                let msg = if !errors.is_null() {
                    let vtbl = &*(*errors).vtbl;
                    let ptr = (vtbl.get_buffer_pointer)(errors as *mut c_void);
                    let len = (vtbl.get_buffer_size)(errors as *mut c_void);
                    let s = String::from_utf8_lossy(std::slice::from_raw_parts(ptr, len)).to_string();
                    (vtbl.release)(errors as *mut c_void);
                    s
                } else {
                    String::new()
                };
                panic!("D3DCompile({entry}, {profile}) failed with 0x{:08X}: {msg}", hr as u32);
            }
            if !errors.is_null() {
                let vtbl = &*(*errors).vtbl;
                (vtbl.release)(errors as *mut c_void);
            }
            assert!(!code.is_null());
            let vtbl = &*(*code).vtbl;
            let ptr = (vtbl.get_buffer_pointer)(code as *mut c_void);
            let len = (vtbl.get_buffer_size)(code as *mut c_void);
            let bytes = std::slice::from_raw_parts(ptr, len);
            std::fs::write(out_dir.join(filename), bytes).expect("write dxbc");
            (vtbl.release)(code as *mut c_void);
        }
    }
}
