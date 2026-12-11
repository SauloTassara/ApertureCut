#[tokio::main]
async fn main(){
    if let Err(e)=aperture_native::relay::run().await{eprintln!("{e}");std::process::exit(1);}
}
