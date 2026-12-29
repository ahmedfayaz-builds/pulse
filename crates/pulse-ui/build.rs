fn main() {
    #[cfg(windows)]
    {
        // Version info is read by Windows and checked by the code signing
        // service, so ProductName and ProductVersion must stay stable.
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/pulse.ico");
        res.set("ProductName", "Pulse");
        res.set("FileDescription", "Pulse network speed tester");
        res.set("CompanyName", "Ahmed Fayaz");
        res.set("OriginalFilename", "pulse-windows-x86_64.exe");
        res.compile().expect("Failed to embed Windows icon resource");
    }
}
