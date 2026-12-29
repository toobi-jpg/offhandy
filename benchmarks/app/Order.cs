// A small form for the job across two programs. Saving gives the number that has to go back into the note.
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Windows.Forms;

class OrderWindow : Form
{
    readonly TextBox customer = new TextBox(), article = new TextBox(), amount = new TextBox();
    readonly CheckBox express = new CheckBox { Text = "Express delivery", AutoSize = true };
    readonly Button save = new Button { Text = "Save order", AutoSize = true, Padding = new Padding(8, 2, 8, 2) };
    readonly Label state = new Label { AutoSize = true, Text = "New order" };
    readonly TableLayoutPanel page = new TableLayoutPanel { Dock = DockStyle.Fill, ColumnCount = 2, Padding = new Padding(20) };

    public OrderWindow()
    {
        Text = "Offhandy Bench";
        Font = new Font("Segoe UI", 10);
        AutoScaleDimensions = new SizeF(96, 96);
        AutoScaleMode = AutoScaleMode.Dpi;
        ClientSize = new Size(460, 280);
        StartPosition = FormStartPosition.Manual;
        Location = new Point(40, 40);
        AcceptButton = save;

        page.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 130));
        page.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
        AddField("Customer", customer);
        AddField("Article number", article);
        AddField("Quantity", amount);
        page.Controls.Add(express, 1, 3);
        page.Controls.Add(save, 1, 4);
        page.Controls.Add(state, 1, 5);
        save.Click += (s, e) => SaveOrder();
        Controls.Add(page);
    }

    void AddField(string name, Control field)
    {
        field.Dock = DockStyle.Fill;
        page.Controls.Add(new Label { Text = name + ":", AutoSize = true, Anchor = AnchorStyles.Left });
        page.Controls.Add(field);
    }

    void SaveOrder()
    {
        int pieces;
        if (customer.Text.Trim() == "" || article.Text.Trim() == "" || !int.TryParse(amount.Text, out pieces)) { state.Text = "Please fill in all fields."; return; }
        Program.Add("orders", new Dictionary<string, object> { { "customer", customer.Text }, { "article", article.Text }, { "amount", pieces }, { "express", express.Checked } });
        Program.Save();
        state.Text = "Saved as order " + Program.Record("next")["number"];
        page.Enabled = false;
    }
}
