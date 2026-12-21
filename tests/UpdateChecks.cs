using IDock;
using System.IO;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;

internal static class UpdateChecks
{
    private static void Reject(Action action,string label)
    {
        try { action(); }
        catch (InvalidDataException) { Console.WriteLine($"PASS rejected {label}"); return; }
        throw new Exception("Unexpected acceptance: "+label);
    }

    internal static void Run()
    {
        using var key=ECDsa.Create(ECCurve.NamedCurves.nistP256);
        using var other=ECDsa.Create(ECCurve.NamedCurves.nistP256);
        const string version="1.2.3";
        byte[] data=Encoding.UTF8.GetBytes("iDock release fixture");
        var sha256=Convert.ToHexString(SHA256.HashData(data)).ToLowerInvariant();
        var size=data.Length;
        var text=Encoding.UTF8.GetBytes($"iDock/win-x64/v1\n{version}\n{size}\n{sha256}");
        var signature=Convert.ToBase64String(key.SignData(text,HashAlgorithmName.SHA256));
        var record="<!-- idock-update-v1 "+JsonSerializer.Serialize(new {version,size,sha256,signature})+" -->";
        var update=UpdatePackage.Verify("Notes\n"+record,version,key);
        if(update.Url!="https://github.com/LeeeeCm/iDock/releases/download/1.2.3/iDock-1.2.3-Setup-x64.exe")
            throw new Exception("Unexpected release URL");
        void Check(byte[] input)=>update.VerifyFileAsync(new MemoryStream(input),default).GetAwaiter().GetResult();
        Check(data);
        Console.WriteLine("PASS valid update");
        Reject(()=>UpdatePackage.Verify("",version,key),"no signature");
        Reject(()=>UpdatePackage.Verify(record+record,version,key),"ambiguous manifest");
        Reject(()=>UpdatePackage.Verify(record,"1.2.4",key),"tag mismatch");
        Reject(()=>UpdatePackage.Verify(record.Replace(version,"1.2.4"),"1.2.4",key),"modified version");
        Reject(()=>UpdatePackage.Verify(record.Replace(sha256,new string('a',64)),version,key),"modified digest");
        Reject(()=>UpdatePackage.Verify(record,version,other),"foreign signing key");
        Reject(()=>UpdatePackage.Parse(record,version),"untrusted key in production");
        Reject(()=>Check(data[..^1]),"truncated EXE");
        data[0]^=1;
        Reject(()=>Check(data),"modified EXE");
    }

    internal static async Task Release(string version,string notes,string path)
    {
        var package=UpdatePackage.Parse(await File.ReadAllTextAsync(notes),version);
        if (package.Version!=UpdatePackage.Current) throw new Exception("Version differs from the build");
        using var stream=File.OpenRead(path);
        await package.VerifyFileAsync(stream,default);
        Console.WriteLine("PASS signed installer "+version);
    }

    internal static async Task Online(string version)
    {
        var update=await UpdatePackage.CheckAsync(default);
        if (update.Version.ToString()!=version || update.Version!=UpdatePackage.Current)
            throw new Exception("Unexpected public version");
        Console.WriteLine("PASS verified public release "+update.Url);
    }
}
