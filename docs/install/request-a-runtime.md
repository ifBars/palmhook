# Request a runtime

If Palmhook has no matching build for your runtime or you want to report an adapter problem, use the [Runtime or adapter request form](https://github.com/ifBars/palmhook/issues/new?template=runtime-request.yml).

Run setup with the original runtime executable. If setup recognizes the executable name, you can also pass its folder.

```powershell
.\palmhook-setup.exe --request "<original runtime exe>"
```

Open the link setup prints. It includes the executable name and SHA-256, the runtime name when setup recognizes it, and any version recorded in the file. Check those details and add the source repository URL and the release tag or commit you used.

If you do not have setup, fill out the form manually. PowerShell can calculate the hash.

```powershell
Get-FileHash "<original runtime exe>" -Algorithm SHA256
```

The hash lets setup match your executable with the right build. The repository and revision let us check whether the adapter can be built from public source. If you can test a build, include your GPU and Windows version. If an existing adapter breaks, include the steps and console output as text. Keep executables, game files and screenshots out of the report.

If you maintain a runtime, see [Other runtimes](other-forks.md) for the four integration points. A runtime with the Palmhook host built in can use setup to install just the mods and launcher.
