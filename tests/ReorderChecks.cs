using System.Reflection;
using System.Windows;
using System.Windows.Controls;
using IDock;
using IDock.Controls;
using static SurfaceChecks;

internal static class ReorderChecks
{
    internal static void Run()
    {
        var app=new Application { ShutdownMode=ShutdownMode.OnExplicitShutdown };
        var window=new DockWindow(false,false);
        var control=window.Dock;
        var list=(ListBox)control.FindName("ItemsView");
        var slot=(Border)control.FindName("DropSlot");
        const BindingFlags flags=BindingFlags.NonPublic|BindingFlags.Instance;
        object? Call(string name,params object[] args)=>typeof(DockControl).GetMethod(name,flags)!.Invoke(control,args);
        void Set(string name,object point)=>typeof(DockControl).GetField(name,flags)!.SetValue(control,point);
        FrameworkElement Item(int index)=>(FrameworkElement)list.ItemContainerGenerator.ContainerFromIndex(index);
        void Start()
        {
            Set("pressedItem",control.Items[0]);
            Set("pressedPoint",new Point(0,control.ActualHeight*.5));
            Call("BeginItemDrag",control.Items[0]);
        }
        void Move(double x)
        {
            Set("lastPointerPoint",new Point(x,control.ActualHeight*.5));
            Call("UpdateActiveItemDrag");
        }
        void Rest()
        {
            Pump(230);
            if (control.IsDraggingItem || slot.IsVisible || Enumerable.Range(0,3).Any(i=>
                !Item(i).RenderTransform.Value.IsIdentity || Item(i).Opacity!=1))
            {
                Console.WriteLine($"drag={control.IsDraggingItem}, slot={slot.IsVisible}, active={window.IsActive}");
                for(int i=0;i<3;i++) Console.WriteLine($"index={i} transform={Item(i).RenderTransform.Value} opacity={Item(i).Opacity}");
                Pump(220);
                for(int i=0;i<3;i++) Console.WriteLine($"after index={i} transform={Item(i).RenderTransform.Value}");
                throw new Exception("Stale drag state");
            }
        }
        try
        {
            window.Show();
            foreach (var edge in Enum.GetValues<DockEdge>())
            {
                window.Apply(new() { Pins=[new("Files"),new("Notes"),new("Calculator")], Edge=edge });
                Pump(280);
                var centers=(List<double>)Call("GetItemCenters")!;
                Start();
                Set("pressedPoint",new Point(centers[0],control.ActualHeight*.5));
                Move(centers[2]+2);
                Pump(55);
                if (!slot.IsVisible || slot.Width<control.IconSize || Item(1).RenderTransform.Value.OffsetX>=0 ||
                    Item(0).Opacity>=1 || control.Items[0].Id!="Files") throw new Exception("No live gap");
                Move(centers[1]+1);
                Pump(200);
                if (Math.Abs(slot.RenderTransform.Value.OffsetX+slot.Width/2-centers[1])>.5 ||
                    Math.Abs(Item(2).RenderTransform.Value.OffsetX)>.5) throw new Exception("Bad retarget");
                control.CancelInteraction();
                Rest();
                if (control.Items[0].Id!="Files") throw new Exception("Cancel committed");
                Start();
                Set("pressedPoint",new Point(centers[0],control.ActualHeight*.5));
                Move(centers[2]+1);
                Pump(80);
                Call("CompleteItemDrag");
                Rest();
                if (control.Items[2].Id!="Files") throw new Exception("Wrong drop position");
                control.FocusItem("Files");
                Call("HandleKeyAction",DockKeyAction.ReorderBackward);
                Rest();
                if (control.Items[1].Id!="Files") throw new Exception("Keyboard drop failed");
                Console.WriteLine($"PASS {edge} live gap, retarget, escape, drop, keyboard");
            }
        }
        finally { window.Close(); }
    }
}
