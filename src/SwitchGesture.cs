namespace IDock;

[Flags]
internal enum SwitchBindings { None=0, Apps=1, Overview=2, Viewing=4 }
internal enum SwitchCommand { None, Next, Previous, Commit, Cancel, Overview, Left, Right, Up, Down }

// The hook handles only these chords and their paired releases. The dispatcher
// owns all window work, including the hold timer and the actual switch.
internal struct SwitchGesture
{
    private bool altHeld;
    private int captured;

    internal bool Step(int key,bool up,bool alt,bool win,bool shift,bool control,SwitchBindings enabled,
        out SwitchCommand command)
    {
        command=SwitchCommand.None;
        int bit=key switch { 9=>1,27=>2,13=>4,37=>8,38=>16,39=>32,40=>64,_=>0 };
        if (up)
        {
            if ((captured&bit)!=0) { captured&=~bit; return true; }
            if (altHeld && key is 0x12 or 0xa4 or 0xa5)
            {
                altHeld=false;
                command=SwitchCommand.Commit;
            }
            return false;
        }
        bool overview=(enabled&SwitchBindings.Viewing)!=0;
        if (!control && key==9 && alt!=win)
        {
            if (alt && (enabled&SwitchBindings.Apps)!=0)
            {
                altHeld=true;
                command=shift ? SwitchCommand.Previous : SwitchCommand.Next;
            }
            if (win && !shift && (enabled&SwitchBindings.Overview)!=0)
            {
                if ((captured&bit)!=0) return true;
                command=SwitchCommand.Overview;
            }
        }
        else if (!control && !win && (altHeld || overview))
        {
            command=key switch
            {
                27=>SwitchCommand.Cancel, 13=>SwitchCommand.Commit,
                37=>SwitchCommand.Left, 38=>SwitchCommand.Up, 39=>SwitchCommand.Right, 40=>SwitchCommand.Down,
                9 when overview=>shift ? SwitchCommand.Left : SwitchCommand.Right,
                _=>SwitchCommand.None
            };
            if (command is SwitchCommand.Commit or SwitchCommand.Cancel) altHeld=false;
        }
        if (command!=SwitchCommand.None) { captured|=bit; return true; }
        if (altHeld && key is not (0x10 or 0xa0 or 0xa1 or 0x12 or 0xa4 or 0xa5 or 0xe8))
        {
            altHeld=false;
            command=SwitchCommand.Cancel;
        }
        return false;
    }
}
