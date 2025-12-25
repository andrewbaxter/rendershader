use {
    wgsl_bindgen::{
        GlamWgslTypeMap,
        WgslBindgenError,
        WgslBindgenOptionBuilder,
        WgslTypeSerializeStrategy,
    },
};

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=src/base.wgsl");
    match (|| {
        WgslBindgenOptionBuilder::default()
            .workspace_root("shaders")
            .add_entry_point("src/base.wgsl")
            .serialization_strategy(WgslTypeSerializeStrategy::Bytemuck)
            .type_map(GlamWgslTypeMap)
            .output("src/shader_gen.rs")
            //. .output(PathBuf::from(env::var("OUT_DIR").unwrap()).join("shader_gen.rs"))
            .build()?
            .generate()?;
        return Ok(()) as Result<_, WgslBindgenError>;
    })() {
        Ok(_) => { },
        Err(e) => {
            match e {
                WgslBindgenError::NagaModuleComposeError { entry, msg, inner } => {
                    eprintln!("{}\n{}\n{}", entry, msg, inner);
                    panic!();
                },
                e => {
                    panic!("{:?}", e);
                },
            }
        },
    }
}
