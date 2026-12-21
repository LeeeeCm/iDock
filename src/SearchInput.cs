using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;

namespace IDock;

// Keep the native editor in charge of IME text, selection and horizontal scrolling.
// Only act on Enter or navigation keys after the composition has finished.
public sealed class SearchInput : TextBox
{
    public static readonly DependencyProperty ComposingProperty = DependencyProperty.Register(
        nameof(Composing), typeof(bool), typeof(SearchInput), new PropertyMetadata(false));

    public bool Composing
    {
        get => (bool)GetValue(ComposingProperty);
        private set => SetValue(ComposingProperty,value);
    }

    public SearchInput()
    {
        TextCompositionManager.AddPreviewTextInputStartHandler(this,(_,_)=>Composing=true);
        TextCompositionManager.AddPreviewTextInputUpdateHandler(this,(_,_)=>Composing=true);
        AddHandler(TextCompositionManager.PreviewTextInputEvent,
            new TextCompositionEventHandler((_,_)=>Composing=false),true);
        LostKeyboardFocus+=(_,_)=>Composing=false;
    }

    internal SearchInput(string prompt,string? name=null) : this()
    {
        Tag=prompt;
        AutomationProperties.SetName(this,name??prompt);
    }

    internal bool Editing(KeyEventArgs e) => Composing || e.Key is Key.ImeProcessed or Key.DeadCharProcessed;
}
