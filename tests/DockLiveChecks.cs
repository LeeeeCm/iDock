using IDock;
using IDock.Controls;
using System.IO;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Media;
using System.Windows.Threading;
using static SurfaceChecks;

internal static class DockLiveChecks
{
    internal static void Document(string file)
    {
        var app=new Application();
        var timeout=new DispatcherTimer {Interval=TimeSpan.FromSeconds(25)};
        timeout.Tick+=(_,_)=>app.Shutdown();
        timeout.Start();
        app.Run(new Window { Title=Path.GetFileName(file), Width=400, Height=250,
            WindowStartupLocation=WindowStartupLocation.CenterScreen });
    }

    private static void Wait(Func<bool> ok,string label)
    {
        for(int i=0;i<150 && !ok();i++) Pump(30);
        if (!ok()) throw new Exception(label);
        Console.WriteLine("PASS "+label);
    }

    private static Button? Find(DependencyObject node,string id)
    {
        if(node is Button {DataContext:DockItemState item} button && item.Id==id) return button;
        for(int i=0;i<VisualTreeHelper.GetChildrenCount(node);i++)
            if(Find(VisualTreeHelper.GetChild(node,i),id) is { } child) return child;
        return null;
    }

    internal static void Run()
    {
        var app=new Application {ShutdownMode=ShutdownMode.OnExplicitShutdown};
        SynchronizationContext.SetSynchronizationContext(new DispatcherSynchronizationContext());
        using var host=new DesktopHost(false,true);
        host.Start(false);
        Wait(()=>host.Preferences.KnownWindowsPins!=null,"initial pin import");
        var dock=(DockWindow)app.MainWindow;
        string key=Guid.NewGuid().ToString("N");
        var folder=Directory.CreateTempSubdirectory("idock-live-");
        var files=Enumerable.Range(0,15).Select(i=>Path.Combine(folder.FullName,$"iDock fixture {key} {i:D2}.txt")).ToArray();
        var target=new LaunchTarget(Environment.ProcessPath!);
        var native=new NativeWindows();
        WindowRef? window=null;
        try
        {
            foreach(var file in files) File.WriteAllText(file,"test");
            dock.ImportPins(host.Preferences with {Pins=[new(key,folder.FullName,true),new("editor",target.FileName)]});
            Pump(300);
            void Click(string id)=> (Find(dock.Dock,id) ?? throw new Exception("Missing "+id)).RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            Click(key);
            Pump(500);
            var panel=app.Windows.OfType<BarPanel>().Single(p=>p.FolderPath==folder.FullName);
            var grid=(UniformGrid)panel.Rows.Children[0];
            Wait(()=>grid.Children.Count==12,"folder grid");
            ((DockPanel)panel.Rows.Children[2]).Children[1].RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            Wait(()=>grid.Children.Count==3,"folder next page");
            ((SearchInput)panel.SearchHost.Child).Text=" 07.txt";
            Wait(()=>grid.Children.Count==1,"folder search");
            panel.ExitPanel();
            Pump(300);
            var action=new DocumentActions(target,null);
            var editor=Find(dock.Dock,"editor") ?? throw new Exception("Missing editor pin");
            var data=new DataObject(DataFormats.FileDrop,new[]{files[0]});
            var drop=(DragEventArgs)Activator.CreateInstance(typeof(DragEventArgs),
                System.Reflection.BindingFlags.NonPublic|System.Reflection.BindingFlags.Instance,null,
                [data,DragDropKeyStates.None,DragDropEffects.Copy,editor,new Point(editor.ActualWidth/2,editor.ActualHeight/2)],null)!;
            drop.RoutedEvent=DragDrop.PreviewDropEvent;
            editor.RaiseEvent(drop);
            if(!drop.Handled || drop.Effects!=DragDropEffects.Copy) throw new Exception("Document drop rejected");
            Wait(()=>(window=native.Find(target).FirstOrDefault(w=>w.Title==Path.GetFileName(files[0])))!=null,"document launch with spaces");
            if (!action.Recent(default).Contains(files[0])) throw new Exception("recent document");
            Console.WriteLine("PASS recent document");
            var display=dock.Screen!;
            Display.SetWindowPos(window!.Handle,0,display.Work.Left+100,display.Work.Top+120,400,250,0x14);
            Pump(250);
            dock.UpdateApps(native.Snapshot());
            Pump(200);
            window=window with {Monitor=display.Handle};
            dock.MinimizeWindow(target,window);
            Console.WriteLine($"minimize thumbnails={WindowThumbnail.LiveCount}");
            Wait(()=>NativeWindows.Minimized(window),"native minimize");
            Pump(320);
            dock.Activate();
            Click("editor");
            Wait(()=>!NativeWindows.Minimized(window),"Dock restore");
            Pump(350);
            Wait(()=>WindowThumbnail.LiveCount==0,"thumbnail release");
        }
        finally
        {
            if (window!=null) NativeWindows.ChangeWindow(target,window,true);
            foreach(var file in files) File.Delete(file);
            folder.Delete();
        }
    }
}
