using System.ComponentModel;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Threading;

namespace IDock.Controls;

public partial class DockControl : UserControl
{
    public static readonly DependencyProperty ItemsProperty = DependencyProperty.Register(
        nameof(Items), typeof(IReadOnlyList<DockItemState>), typeof(DockControl),
        new PropertyMetadata(Array.Empty<DockItemState>()));

    public static readonly DependencyProperty IconSizeProperty = DependencyProperty.Register(
        nameof(IconSize), typeof(double), typeof(DockControl),
        new PropertyMetadata(48.0));

    public static readonly DependencyProperty SlotMarginProperty = DependencyProperty.Register(
        nameof(SlotMargin), typeof(Thickness), typeof(DockControl), new PropertyMetadata(new Thickness(2)));

    public Thickness SlotMargin
    {
        get => (Thickness)GetValue(SlotMarginProperty);
        set => SetValue(SlotMarginProperty, value);
    }

    public static readonly DependencyProperty ReducedMotionProperty = DependencyProperty.Register(
        nameof(ReducedMotion), typeof(bool), typeof(DockControl),
        new PropertyMetadata(false));

    public static readonly DependencyProperty UseHighContrastProperty = DependencyProperty.Register(
        nameof(UseHighContrast), typeof(bool), typeof(DockControl),
        new PropertyMetadata(false, OnUseHighContrastChanged));

    public static readonly DependencyProperty ItemTemplateProperty = DependencyProperty.Register(
        nameof(ItemTemplate), typeof(DataTemplate), typeof(DockControl),
        new PropertyMetadata(null));

    private readonly DockDragTracker dragTracker = new();
    private readonly DispatcherTimer dragTimer;
    private DockItemState? pressedItem;
    private Point pressedPoint;
    private Point lastPointerPoint;
    private bool itemDragging;
    private bool completingDrag;
    private bool systemSubscribed;

    public DockControl()
    {
        InitializeComponent();
        ItemTemplate ??= (DataTemplate)Resources["FallbackItemTemplate"];
        ReducedMotion = !SystemParameters.ClientAreaAnimation;
        UseHighContrast = SystemParameters.HighContrast;

        dragTimer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(20) };
        dragTimer.Tick += (_, _) => UpdateActiveItemDrag();
        settleDeadline.Tick+=(_,_)=>FinishMoves();

        ItemsView.PreviewMouseLeftButtonDown += OnItemMouseDown;
        ItemsView.PreviewMouseMove += OnItemMouseMove;
        ItemsView.PreviewMouseLeftButtonUp += OnItemMouseUp;
        ItemsView.LostMouseCapture += OnItemLostMouseCapture;
        ItemsView.PreviewKeyDown += OnItemsPreviewKeyDown;
        ItemsView.GotFocus += OnItemsGotFocus;

        Surface.DragEnter += OnExternalDragOver;
        Surface.DragOver += OnExternalDragOver;
        Surface.DragLeave += OnExternalDragLeave;
        Surface.Drop += OnExternalDrop;

        Loaded += (_, _) => SubscribeSystemParameters();
        Unloaded += (_, _) =>
        {
            CancelInteraction();
            FinishMoves();
            UnsubscribeSystemParameters();
        };
        PreviewKeyDown += OnPreviewKeyDownForCancel;
        ApplyHighContrastVisual();
    }

    public IReadOnlyList<DockItemState> Items
    {
        get => (IReadOnlyList<DockItemState>)GetValue(ItemsProperty);
        set => SetValue(ItemsProperty, value);
    }

    public double IconSize
    {
        get => (double)GetValue(IconSizeProperty);
        set => SetValue(IconSizeProperty, value);
    }

    public bool ReducedMotion
    {
        get => (bool)GetValue(ReducedMotionProperty);
        set => SetValue(ReducedMotionProperty, value);
    }

    public bool UseHighContrast
    {
        get => (bool)GetValue(UseHighContrastProperty);
        set => SetValue(UseHighContrastProperty, value);
    }

    public DataTemplate? ItemTemplate
    {
        get => (DataTemplate?)GetValue(ItemTemplateProperty);
        set => SetValue(ItemTemplateProperty, value);
    }

    public string? FocusedItemId { get; private set; }

    public event EventHandler<DockPinIntentEventArgs>? PinIntent;
    public event EventHandler<DockStackIntentEventArgs>? StackIntent;
    public event EventHandler<DockReorderIntentEventArgs>? ReorderIntent;
    public event EventHandler<DockUnpinIntentEventArgs>? UnpinIntent;
    public event EventHandler<DockInteractionCancelledEventArgs>? InteractionCancelled;

    public bool FocusItem(string itemId)
    {
        var index = IndexOfItem(itemId);
        if (index < 0) return false;
        ItemsView.UpdateLayout();
        ItemsView.ScrollIntoView(Items[index]);
        ItemsView.UpdateLayout();
        if (ItemsView.ItemContainerGenerator.ContainerFromIndex(index) is not ListBoxItem container) return false;
        return container.Focus();
    }

    public bool CancelInteraction() => CancelActiveInteraction();
    public bool IsDraggingItem => itemDragging;
    public bool VerticalDock { get; set; }

    private static void OnUseHighContrastChanged(DependencyObject source, DependencyPropertyChangedEventArgs e) =>
        ((DockControl)source).ApplyHighContrastVisual();

    private void ApplyHighContrastVisual()
    {
        if (!IsInitialized) return;
        Chrome.BorderThickness = UseHighContrast ? new Thickness(2) : new Thickness(0);
        InsertionIndicator.Background = UseHighContrast
            ? SystemColors.HighlightBrush
            : new SolidColorBrush(Color.FromArgb(0x66, 0xA9, 0xDF, 0xFF));
    }

    private void SubscribeSystemParameters()
    {
        if (systemSubscribed) return;
        SystemParameters.StaticPropertyChanged += OnSystemParameterChanged;
        systemSubscribed = true;
    }

    private void UnsubscribeSystemParameters()
    {
        if (!systemSubscribed) return;
        SystemParameters.StaticPropertyChanged -= OnSystemParameterChanged;
        systemSubscribed = false;
    }

    private void OnSystemParameterChanged(object? sender, PropertyChangedEventArgs e)
    {
        if (e.PropertyName == nameof(SystemParameters.HighContrast))
            UseHighContrast = SystemParameters.HighContrast;
        else if (e.PropertyName == nameof(SystemParameters.ClientAreaAnimation))
            ReducedMotion = !SystemParameters.ClientAreaAnimation;
    }

    private void OnItemsGotFocus(object sender, RoutedEventArgs e)
    {
        var container = FindAncestor<ListBoxItem>(e.OriginalSource as DependencyObject);
        if (container?.DataContext is DockItemState item) FocusedItemId = item.Id;
    }

    private void OnItemMouseDown(object sender, MouseButtonEventArgs e)
    {
        var container = FindAncestor<ListBoxItem>(e.OriginalSource as DependencyObject);
        if (container?.DataContext is not DockItemState item) return;
        container.Focus();
        pressedItem = item;
        pressedPoint = e.GetPosition(Surface);
        lastPointerPoint = pressedPoint;
    }

    private void OnItemMouseMove(object sender, MouseEventArgs e)
    {
        if (pressedItem == null || e.LeftButton != MouseButtonState.Pressed) return;
        lastPointerPoint = e.GetPosition(Surface);
        if (!itemDragging)
        {
            var delta = lastPointerPoint - pressedPoint;
            if (Math.Abs(delta.X) < 4 && Math.Abs(delta.Y) < 4) return;
            BeginItemDrag(pressedItem);
        }
        if (itemDragging)
        {
            UpdateActiveItemDrag();
            e.Handled = true;
        }
    }

    private void BeginItemDrag(DockItemState item)
    {
        var index = IndexOfItem(item.Id);
        if (index < 0 || !item.IsPinned) return;
        var centers = GetItemCenters();
        if (centers.Count != Items.Count) return;
        var pinned = centers.Take(Items.TakeWhile(x=>x.IsPinned).Count()).ToArray();
        if (index>=pinned.Length) return;
        dragTracker.BeginItemDrag(item.Id,index,pinned);
        Lift(index,pinned);
        itemDragging = true;
        dragTimer.Start();
    }

    private void UpdateActiveItemDrag()
    {
        if (!itemDragging || !dragTracker.IsActive) return;
        var update = dragTracker.Update(lastPointerPoint.X, OutsideDistance(lastPointerPoint), Now());
        RenderDragUpdate(update);
    }

    private void RenderDragUpdate(DockDragUpdate update)
    {
        PreviewSlot(update);
        UnpinCue.Visibility = update.UnpinArmed ? Visibility.Visible : Visibility.Collapsed;
    }

    private void OnItemMouseUp(object sender, MouseButtonEventArgs e)
    {
        if (!itemDragging)
        {
            pressedItem = null;
            return;
        }

        lastPointerPoint=e.GetPosition(Surface);
        CompleteItemDrag();
        e.Handled = true;
    }

    private void CompleteItemDrag()
    {
        completingDrag = true;
        UpdateActiveItemDrag();
        var completion = dragTracker.Complete();
        CapturePositions();
        CleanupItemDrag();
        completingDrag = false;

        if (completion.RequestsUnpin)
            UnpinIntent?.Invoke(this, new DockUnpinIntentEventArgs(completion.ItemId, DockIntentSource.Pointer));
        else if (completion.RequestsReorder)
            ReorderIntent?.Invoke(this, new DockReorderIntentEventArgs(
                completion.ItemId, completion.StartIndex, completion.TargetIndex, DockIntentSource.Pointer));
        SettlePositions();
    }

    private void OnItemLostMouseCapture(object sender, MouseEventArgs e)
    {
        if (itemDragging && !completingDrag) CancelItemDrag("item-drag");
        pressedItem = null;
    }

    private void CancelItemDrag(string interaction)
    {
        if (dragTracker.IsActive) dragTracker.Cancel();
        if (!itemDragging) return;
        CapturePositions();
        CleanupItemDrag();
        SettlePositions();
        InteractionCancelled?.Invoke(this, new DockInteractionCancelledEventArgs(interaction));
    }

    private void CleanupItemDrag()
    {
        dragTimer.Stop();
        itemDragging = false;
        if (ItemsView.IsMouseCaptureWithin && Mouse.Captured is UIElement owner) owner.ReleaseMouseCapture();
        pressedItem = null;
        ClearPreview();
        InsertionIndicator.Visibility = Visibility.Collapsed;
        UnpinCue.Visibility = Visibility.Collapsed;
    }

    private void OnItemsPreviewKeyDown(object sender, KeyEventArgs e)
    {
        var key = !VerticalDock ? e.Key : e.Key switch { Key.Up => Key.Left, Key.Down => Key.Right, _ => e.Key };
        if (!DockKeyboardMap.TryMap(key, Keyboard.Modifiers, out var action)) return;
        if (HandleKeyAction(action)) e.Handled = true;
    }

    private void OnPreviewKeyDownForCancel(object sender, KeyEventArgs e)
    {
        if (e.Key == Key.Escape && itemDragging)
        {
            CancelActiveInteraction();
            e.Handled = true;
        }
    }

    private bool HandleKeyAction(DockKeyAction action)
    {
        switch (action)
        {
            case DockKeyAction.FocusPrevious:
                return MoveFocus(-1);
            case DockKeyAction.FocusNext:
                return MoveFocus(1);
            case DockKeyAction.ReorderBackward:
            case DockKeyAction.ReorderForward:
                return RaiseKeyboardReorder(action == DockKeyAction.ReorderForward ? 1 : -1);
            case DockKeyAction.Unpin:
                if (FocusedItemId == null) return false;
                UnpinIntent?.Invoke(this, new DockUnpinIntentEventArgs(FocusedItemId, DockIntentSource.Keyboard));
                return true;
            case DockKeyAction.Cancel:
                return CancelActiveInteraction();
            default:
                return false;
        }
    }

    private bool CancelActiveInteraction()
    {
        if (!itemDragging) return false;
        CancelItemDrag("item-drag");
        return true;
    }

    private bool MoveFocus(int direction)
    {
        if (Items.Count == 0) return false;
        var index = FocusedItemId == null ? (direction > 0 ? -1 : Items.Count) : IndexOfItem(FocusedItemId);
        var target = Math.Max(0, Math.Min(Items.Count - 1, index + direction));
        return FocusItem(Items[target].Id);
    }

    private bool RaiseKeyboardReorder(int direction)
    {
        if (FocusedItemId == null) return false;
        var source = IndexOfItem(FocusedItemId);
        if (source < 0) return false;
        var target = source + direction;
        if (target < 0 || target >= Items.Count || !Items[source].IsPinned || !Items[target].IsPinned) return false;
        CapturePositions();
        ReorderIntent?.Invoke(this, new DockReorderIntentEventArgs(
            FocusedItemId, source, target, DockIntentSource.Keyboard));
        SettlePositions();
        return true;
    }

    private void OnExternalDragOver(object sender, DragEventArgs e)
    {
        if (!e.Data.GetDataPresent(DataFormats.FileDrop))
        {
            e.Effects = DragDropEffects.None;
            HideExternalInsertion();
            e.Handled = true;
            return;
        }

        e.Effects = DragDropEffects.Copy;
        var point = e.GetPosition(Surface);
        var centers = GetItemCenters();
        var index = centers.Count(center => center < point.X);
        if (centers.Count > 0)
        {
            var x = InsertionX(index, centers);
            InsertionIndicator.Margin = new Thickness(Math.Max(0, x - 1.5), 5, 0, 5);
            InsertionIndicator.Visibility = Visibility.Visible;
        }
        e.Handled = true;
    }

    private void OnExternalDragLeave(object sender, DragEventArgs e) => HideExternalInsertion();

    private void OnExternalDrop(object sender, DragEventArgs e)
    {
        HideExternalInsertion();
        if (e.Data.GetData(DataFormats.FileDrop) is not string[] paths || paths.Length == 0) return;
        var point = e.GetPosition(Surface);
        var insertionIndex = GetItemCenters().Count(center => center < point.X);
        var classified = DockDropClassifier.Classify(paths, insertionIndex);
        if (classified.PinPaths.Count > 0)
            PinIntent?.Invoke(this, new DockPinIntentEventArgs(classified.PinPaths, insertionIndex, DockIntentSource.Drop));
        foreach (var folder in classified.StackFolderPaths)
            StackIntent?.Invoke(this, new DockStackIntentEventArgs(folder, insertionIndex, DockIntentSource.Drop));
        e.Handled = true;
    }

    private void HideExternalInsertion()
    {
        if (!itemDragging) InsertionIndicator.Visibility = Visibility.Collapsed;
    }

    private List<double> GetItemCenters()
    {
        ItemsView.UpdateLayout();
        var centers = new List<double>(Items.Count);
        for (var i = 0; i < Items.Count; i++)
        {
            if (ItemsView.ItemContainerGenerator.ContainerFromIndex(i) is not FrameworkElement container) break;
            var center = container.TransformToAncestor(Surface).Transform(new Point(container.ActualWidth / 2, 0));
            centers.Add(center.X-container.RenderTransform.Value.OffsetX);
        }
        return centers;
    }

    private double InsertionX(int targetIndex, IReadOnlyList<double> centers)
    {
        if (centers.Count == 0) return 8;
        var halfStep = (IconSize + 6 + SlotMargin.Left + SlotMargin.Right) / 2;
        if (targetIndex <= 0) return centers[0] - halfStep;
        if (targetIndex >= centers.Count) return centers[^1] + halfStep;
        return (centers[targetIndex - 1] + centers[targetIndex]) / 2;
    }

    private double OutsideDistance(Point point)
    {
        var width = Math.Max(ActualWidth, Surface.ActualWidth);
        var height = Math.Max(ActualHeight, Surface.ActualHeight);
        var dx = point.X < 0 ? -point.X : point.X > width ? point.X - width : 0;
        var dy = point.Y < 0 ? -point.Y : point.Y > height ? point.Y - height : 0;
        return Math.Sqrt(dx * dx + dy * dy);
    }

    private int IndexOfItem(string itemId)
    {
        for (var i = 0; i < Items.Count; i++)
            if (Items[i].Id == itemId) return i;
        return -1;
    }

    private static T? FindAncestor<T>(DependencyObject? node) where T : DependencyObject
    {
        while (node != null)
        {
            if (node is T match) return match;
            node = VisualTreeHelper.GetParent(node);
        }
        return null;
    }

    private static TimeSpan Now() => TimeSpan.FromMilliseconds(Environment.TickCount64);
}
