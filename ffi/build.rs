// Generates the C# P/Invoke declarations for the Unity package from the extern functions in src/lib.rs.
fn main() {
    println!("cargo:rerun-if-changed=src/lib.rs");
    csbindgen::Builder::default()
        .input_extern_file("src/lib.rs")
        .csharp_dll_name("cuewerk_ffi")
        .csharp_dll_name_if("UNITY_IOS && !UNITY_EDITOR", "__Internal")
        .csharp_namespace("Cuewerk")
        .csharp_class_name("NativeMethods")
        .csharp_class_accessibility("internal")
        .generate_csharp_file("../unity/Runtime/NativeMethods.g.cs")
        .expect("generate C# bindings");
}
