fn main() {
    #[cfg(windows)]
    {
        // Gives pulse-cli.exe the same product metadata as the desktop app,
        // which the code signing service checks before it signs a release.
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../pulse-ui/assets/pulse.ico");
        res.set("ProductName", "Pulse");
        res.set("FileDescription", "Pulse command-line speed tester");
        res.set("CompanyName", "Ahmed Fayaz");
        res.set("OriginalFilename", "pulse-cli-windows-x86_64.exe");
        res.compile().expect("Failed to embed Windows version resource");
    }
}
