# SPDX-License-Identifier: GPL-3.0-only
"""Check the offline viewer independently of the PNG and region validation tests."""
from html.parser import HTMLParser
import json
import shutil
import subprocess
import unittest

from control_compare import _VIEWER


class Markup(HTMLParser):
    def __init__(self):
        super().__init__()
        self.ids, self.modes, self.sources, self.controls = [], [], [], []
        self.in_label = False
        self.labelled = set()
        self.feed(_VIEWER)

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        if "id" in attrs:
            self.ids.append(attrs["id"])
        if "data-mode" in attrs:
            self.modes.append(attrs["data-mode"])
        if tag == "label":
            self.in_label = True
            if "for" in attrs:
                self.labelled.add(attrs["for"])
        if tag in ("input", "select"):
            self.controls.append(attrs["id"])
            if self.in_label or attrs.get("aria-label"):
                self.labelled.add(attrs["id"])
        if "src" in attrs or "href" in attrs:
            self.sources.append(tag)

    def handle_endtag(self, tag):
        if tag == "label":
            self.in_label = False


class ControlViewerTest(unittest.TestCase):
    def test_viewer_is_standalone_with_labelled_controls(self):
        markup = Markup()
        self.assertEqual(markup.sources, [])
        self.assertEqual(len(markup.ids), len(set(markup.ids)))
        self.assertEqual(markup.modes, ["pair", "overlay", "compose", "rust"])
        self.assertEqual(_VIEWER.count("__ITEMS__"), 1)
        self.assertNotIn("innerHTML", _VIEWER)
        self.assertEqual(set(markup.controls), {"theme", "scene", "stage", "seek", "crop", "mix"})
        self.assertEqual(set(markup.controls), markup.labelled)

    @unittest.skipUnless(shutil.which("node"), "Optional interaction check needs Node.js")
    def test_scrubbing_modes_and_unknown_names(self):
        names = ["light-picker-drag-idle", "light-glass-sheet-reselected", "light-picker-drag-pressed",
                 "light-picker-drag-drag", "light-glass-sheet-pressed", "light-glass-sheet-idle",
                 "dark-glass-sheet-idle", "dark-glass-sheet-reselected", "dark-__proto__-自定义", "standalone",
                 "dark-glass-sheet-reverse-drag", "dark-glass-sheet-reverse-grip",
                 "dark-glass-sheet-reverse-turn", "dark-glass-sheet-reverse-settled",
                 "adjacent-idle", "adjacent-pressed", "adjacent-middle", "adjacent-settled"]
        rows = [dict(name=name, a=f"a{i}", b=f"b{i}", region=[1, 2, 31, 22],
                     mae=i / 100, regionMae=i / 10, maxAt=[4, 5] if i else None,
                     changedPixels=i, regionChangedPixels=i, maxDelta=i, regionMaxDelta=i)
                for i, name in enumerate(names)]
        rows[0]["pickerValue"] = dict(compose="16∶30", mae=0, changedPixels=0)
        rows[2]["pickerValue"] = dict(rows[0]["pickerValue"], rust="16∶30", match=True)
        rows[3]["pickerValue"] = dict(rows[0]["pickerValue"], rust="16∶31", match=False)
        rows[3]["imagesAt"] = 0
        del rows[3]["a"], rows[3]["b"]
        rows[2]["regionFromIdle"] = dict(composeChangedPixels=1, rustChangedPixels=0, mae=0.125, maxDelta=255)
        rows[15]["a"] = 14
        rows[16]["imagesAt"] = 15
        del rows[16]["a"], rows[16]["b"]
        rows[17]["b"] = 15
        markup = Markup()
        js = _VIEWER.split("<script>", 1)[1].split("</script>", 1)[0]
        js = js.replace("__ITEMS__", json.dumps(rows)[1:-1])
        program = f"const ids={json.dumps(markup.ids)},buttons={json.dumps(markup.modes)};\n"
        result = subprocess.run(["node", "-"], input=program + DOM + js + CHECK,
                                encoding="utf-8", capture_output=True, timeout=20)
        self.assertEqual(result.returncode, 0, result.stderr)


# Run the exact inline script with just the browser operations it uses.
DOM = """
const assert=require("node:assert/strict");
class Option {constructor(text,value){this.text=text;this.value=value;}}
class Element {
  options=[];selectedIndex=-1;attrs={};loads=0;classList={toggle(){}};
  style={setProperty(k,v){this[k]=v;}};
  replaceChildren(){this.options=[];this.selectedIndex=-1;}
  add(o){this.options.push(o);}
  get value(){return this.options[this.selectedIndex]?.value??this.val??"";}
  set value(v){this.val=String(v);}
  setAttribute(k,v){this.attrs[k]=String(v);if(k==="href")this.loads++;}
  append(child){child.parentNode=this;}
}
const nodes=new Map(ids.map(id=>[id,new Element()]));
const document={documentElement:{dataset:{}},getElementById:id=>nodes.get(id),
  querySelectorAll:()=>buttons.map(mode=>Object.assign(new Element(),{dataset:{mode}}))};
nodes.get("crop").checked=true;
nodes.get("mix").value=50;
nodes.get("viewB").append(nodes.get("b"));
"""

CHECK = """
function select(id,n){$(id).selectedIndex=n;$(id).onchange();}
function key(key){let handled=false;$("screens").onkeydown({key,preventDefault(){handled=true;}});return handled;}
assert.deepEqual($("theme").options.map(o=>o.text),["浅色","深色","未标注"]);
assert.deepEqual($("scene").options.map(o=>o.value),["picker-drag","glass-sheet"]);
assert.deepEqual($("stage").options.map(o=>o.value),["idle","pressed","drag"]);
assert.equal($("prev").disabled,true);
assert.match($("bounds").textContent,/RGB 一致/);
assert($("count").textContent.includes("读数匹配 1 / 2"));
assert.doesNotMatch($("source").textContent,/Rust 选中值/);
$("seek").value=1;$("seek").oninput();
assert.equal($("stage").value,"pressed");
assert.equal($("a").attrs.href,"a2");
assert.equal($("b").attrs.href,"b2");
assert.equal($("localMae").textContent,"0.2000");
assert.match($("source").textContent,/Rust 选中值 16∶30（一致）/);
assert.equal($("fullMae").textContent,"0.0200");
assert.equal($("activity").hidden,false);
assert.match($("activity").textContent,/Rust 变化 0 像素/);
assert.match($("activity").textContent,/0.1250/);
assert.equal($("view").attrs.viewBox,"1 2 30 20");
const loads=$("b").loads;
$("crop").checked=false;$("crop").onchange();
assert.equal($("viewB").attrs.viewBox,"0 0 720 1563");
assert.equal($("full").attrs["aria-current"],"true");
assert(key("2"));assert.equal($("b").parentNode,$("view"));
$("mix").value=25;$("mix").oninput();assert.equal($("b").style.opacity,0.25);
key("3");assert.equal($("b").style.opacity,0);
key("4");assert.equal($("a").style.opacity,0);
key("1");assert.equal($("b").parentNode,$("viewB"));
assert.equal($("b").loads,loads);
key("ArrowRight");assert.equal($("next").disabled,true);
assert.equal($("a").attrs.href,"a0");
assert.equal($("b").attrs.href,"b0");
assert.equal($("fullMae").textContent,"0.0300");
assert.match($("source").textContent,/Compose 选中值 16∶30.*Rust 选中值 16∶31（不一致）/);
assert.equal($("activity").hidden,true);
key("ArrowRight");assert.equal($("stage").value,"drag");
key("ArrowLeft");select("scene",1);
assert.equal($("stage").value,"pressed");
key("End");assert.equal($("stage").value,"reselected");select("theme",1);
assert.equal($("scene").value,"glass-sheet");
assert.equal($("stage").value,"reselected");
assert.equal($("a").attrs.href,"a7");
assert(!key("Tab"));
key("Home");assert.equal($("stage").value,"idle");
select("scene",1);assert.equal($("scene").options[1].text,"__proto__");
assert.equal($("stage").options[0].text,"自定义");
select("scene",2);
assert.deepEqual($("stage").options.map(o=>o.value),["settled","grip","turn","drag"]);
select("theme",2);assert.equal($("seek").disabled,true);
assert.equal($("scene").value,"standalone");
assert.equal($("b").attrs.href,"b9");
select("scene",1);
const writes=()=>[$("a").loads,$("b").loads], [a,b]=writes();
key("ArrowRight");assert.deepEqual(writes(),[a,b+1]);
assert.equal($("a").attrs.href,"a14");assert.equal($("b").attrs.href,"b15");
key("ArrowRight");assert.deepEqual(writes(),[a,b+1]);
assert.equal($("fullMae").textContent,"0.1600");
key("ArrowRight");assert.deepEqual(writes(),[a+1,b+1]);
assert.equal($("a").attrs.href,"a17");
key("3");key("Home");assert.deepEqual(writes(),[a+2,b+1]);
assert.equal($("a").attrs.href,"a14");
key("2");assert.equal($("b").attrs.href,"b14");
key("4");key("End");assert.deepEqual(writes(),[a+2,b+3]);
assert.equal($("b").attrs.href,"b15");
key("1");assert.deepEqual(writes(),[a+3,b+3]);assert.equal($("a").attrs.href,"a17");
"""


if __name__ == "__main__":
    unittest.main()
