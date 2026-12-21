using System.Globalization;
using System.IO;
using System.Net.Http;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.RegularExpressions;

namespace IDock;

internal sealed class UpdatePackage
{
    internal const string Latest = "https://api.github.com/repos/LeeeeCm/iDock/releases/latest";
    private const string Marker = "<!-- idock-update-v1 ";
    private const long MaxSize = 256L * 1024 * 1024;
    internal static Version Current { get; } = new(typeof(UpdatePackage).Assembly.GetName().Version!.ToString(3));
    internal Version Version { get; }
    internal string Url { get; }
    private readonly long size;
    private readonly byte[] hash;

    private UpdatePackage(Version version,long size,string digest)
    {
        Version=version;
        this.size=size;
        hash=Convert.FromHexString(digest);
        Url=$"https://github.com/LeeeeCm/iDock/releases/download/{version}/iDock-{version}-Setup-x64.exe";
    }

    internal static UpdatePackage Parse(string notes,string tag)
    {
        using var resource=typeof(UpdatePackage).Assembly.GetManifestResourceStream("iDock.UpdateKey")!;
        using var reader=new StreamReader(resource);
        using var key=ECDsa.Create();
        key.ImportSubjectPublicKeyInfo(Convert.FromBase64String(reader.ReadToEnd()),out _);
        return Verify(notes,tag,key);
    }

    internal static UpdatePackage Verify(string notes,string tag,ECDsa key)
    {
        int start=notes.IndexOf(Marker,StringComparison.Ordinal);
        int end=start<0 ? -1 : notes.IndexOf(" -->",start,StringComparison.Ordinal);
        if (end<0 || end-start>2048 || start!=notes.LastIndexOf(Marker,StringComparison.Ordinal))
            throw new InvalidDataException("Missing or duplicate update record");
        using var json=JsonDocument.Parse(notes[(start+Marker.Length)..end]);
        var entry=json.RootElement;
        string? version=entry.GetProperty("version").GetString();
        long bytes=entry.GetProperty("size").GetInt64();
        string? sha=entry.GetProperty("sha256").GetString();
        string? signature=entry.GetProperty("signature").GetString();
        if (version!=tag || !Version.TryParse(version,out var v) || v.Build<0 || v.Revision>=0 || v.ToString()!=tag ||
            bytes is <=0 or >MaxSize || sha==null || !Regex.IsMatch(sha,@"\A[0-9a-f]{64}\z") || signature==null)
            throw new InvalidDataException("Invalid release metadata");
        var message=Encoding.UTF8.GetBytes($"iDock/win-x64/v1\n{version}\n{bytes.ToString(CultureInfo.InvariantCulture)}\n{sha}");
        if (!key.VerifyData(message,Convert.FromBase64String(signature),HashAlgorithmName.SHA256,
                DSASignatureFormat.IeeeP1363FixedFieldConcatenation))
            throw new InvalidDataException("Invalid release signature");
        return new(v,bytes,sha);
    }

    internal static async Task<UpdatePackage> CheckAsync(CancellationToken token)
    {
        using var client=new HttpClient { Timeout=TimeSpan.FromSeconds(18),MaxResponseContentBufferSize=512*1024 };
        client.DefaultRequestHeaders.UserAgent.ParseAdd($"iDock/{Current.ToString(3)}");
        using var doc=JsonDocument.Parse(await client.GetStringAsync(Latest,token).ConfigureAwait(false));
        var root=doc.RootElement;
        if(root.GetProperty("draft").GetBoolean() || root.GetProperty("prerelease").GetBoolean())
            throw new InvalidDataException("Not a stable release");
        var update=Parse(root.GetProperty("body").GetString()??"",root.GetProperty("tag_name").GetString()??"");
        if (!root.GetProperty("assets").EnumerateArray().Any(asset=>
            asset.GetProperty("browser_download_url").GetString()==update.Url &&
            asset.GetProperty("state").GetString()=="uploaded" && asset.GetProperty("size").GetInt64()==update.size))
            throw new InvalidDataException("Release asset missing");
        return update;
    }

    internal async Task VerifyFileAsync(Stream input,CancellationToken token)
    {
        if (input.Length!=size) throw new InvalidDataException("Invalid installer size");
        var actual=await SHA256.HashDataAsync(input,token).ConfigureAwait(false);
        if (!CryptographicOperations.FixedTimeEquals(hash,actual))
            throw new InvalidDataException("Installer verification failed");
    }

    // The signed version selects a fixed GitHub URL. Never run a URL or command supplied in release notes.
    internal async Task DownloadAsync(string path,CancellationToken token)
    {
        if (Version<=Current) throw new InvalidOperationException("Update must be newer");
        using var client=new HttpClient();
        using var response=await client.GetAsync(Url,HttpCompletionOption.ResponseHeadersRead,token).ConfigureAwait(false);
        response.EnsureSuccessStatusCode();
        if (response.RequestMessage?.RequestUri?.Scheme!="https" ||
            response.Content.Headers.ContentLength is long length && length!=size)
            throw new InvalidDataException("Unexpected response");
        await using var input=await response.Content.ReadAsStreamAsync(token).ConfigureAwait(false);
        await using var output=new FileStream(path,FileMode.CreateNew,FileAccess.Write,FileShare.None,65536,true);
        byte[] buffer=new byte[65536];
        int read;
        while ((read=await input.ReadAsync(buffer,token).ConfigureAwait(false))>0)
        {
            if (output.Position+read>size) throw new InvalidDataException("Oversized installer");
            await output.WriteAsync(buffer.AsMemory(0,read),token).ConfigureAwait(false);
        }
        if(output.Position!=size) throw new InvalidDataException("Truncated installer");
    }
}
