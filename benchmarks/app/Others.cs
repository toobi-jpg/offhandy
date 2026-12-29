// What tasks.py needs from windows of other programs.
//   offhandy-bench.exe close-notes WINDOW   closes the tabs of this Notepad window without saving, so Notepad keeps nothing of a run
using System;
using System.Threading;
using System.Windows.Automation;

static class Others
{
    static AutomationElement Find(AutomationElement root, string id)
    {
        return root.FindFirst(TreeScope.Descendants, new PropertyCondition(AutomationElement.AutomationIdProperty, id));
    }

    static bool Press(AutomationElement button)
    {
        if (button == null) return false;
        ((InvokePattern)button.GetCurrentPattern(InvokePattern.Pattern)).Invoke();
        return true;
    }

    public static void Run(string command, IntPtr window)
    {
        var root = AutomationElement.FromHandle(window);
        // The ids of the buttons are the same in every language. SecondaryButton is "Don't save". A tab with a new text has no button to close it until it is empty.
        for (var end = DateTime.Now.AddSeconds(8); DateTime.Now < end; Thread.Sleep(200))
        {
            try
            {
                if (Press(Find(root, "SecondaryButton")) || Press(Find(root, "CloseButton"))) continue;
                var text = root.FindFirst(TreeScope.Descendants, new PropertyCondition(AutomationElement.ControlTypeProperty, ControlType.Document));
                ((ValuePattern)text.GetCurrentPattern(ValuePattern.Pattern)).SetValue("");
            }
            catch (Exception error)
            {
                if (error is ElementNotAvailableException || error is NullReferenceException) return;  // the last tab has closed the window
                throw;
            }
        }
    }
}
