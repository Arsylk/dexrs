#!/usr/bin/env python3
"""Generates the K4-8 builder-row test DEX files (decisions-K4 K4-8; k4-builders-design.md).

Each case is a copy of a coroutine fixture (baksmali of fixtures/dex/kotlin-<set>.dex, Kotlin
metadata kept) with one method body edited by exact text replacement, assembled with smali:

  python3 -I gen.py <jadx lib dir with smali/baksmali jars> <repo root>

Writes <case>.dex next to this script. Every replacement must match exactly once.
"""
import os, shutil, subprocess, sys, tempfile

LIB, ROOT = sys.argv[1], sys.argv[2]
HERE = os.path.dirname(os.path.abspath(__file__))
CP = os.path.join(LIB, "*")

CO = ("coroutines", "fx/kotlin/coroutines/CoroutinesKt.smali")
CX = ("coroutinesx.r8", "fx/kotlin/coroutinesx/CoroutinesXKt.smali")

SPUT = "    sput-object v0, Lfx/kotlin/coroutines/CoroutinesKt;->parked:Lkotlin/coroutines/Continuation;\n"
PROBE_CO = "    invoke-static {p0}, Lkotlin/coroutines/jvm/internal/DebugProbesKt;->probeCoroutineSuspended(Lkotlin/coroutines/Continuation;)V\n"
INITC = "    invoke-virtual {v0}, Lkotlinx/coroutines/CancellableContinuationImpl;->initCancellability()V\n"
REQ = "    invoke-virtual {p0, p1, v1}, Lfx/kotlin/coroutinesx/Service;->request(ILfx/kotlin/coroutinesx/Callback;)V\n"
GETRES = "    move-result-object p0\n\n    .line 191\n"

CASES = {
    # sCUOR (CoroutinesKt.intrinsic, d8)
    "sc_return_in_region": (CO, "intrinsic", [(SPUT, SPUT + "    if-eqz v0, :early\n"),
                                             ("    return-object v0\n", "    return-object v0\n\n    :early\n    return-object v0\n")]),
    "sc_instance_of": (CO, "intrinsic", [(SPUT, SPUT + "    instance-of v1, v0, Lkotlin/coroutines/jvm/internal/ContinuationImpl;\n")]),
    "sc_k_receiver": (CO, "intrinsic", [(SPUT, SPUT + "    invoke-virtual {v0}, Ljava/lang/Object;->hashCode()I\n")]),
    "sc_suspend_call": (CO, "intrinsic", [(SPUT, SPUT + "    invoke-static {v0}, Lfx/kotlin/coroutines/CoroutinesKt;->await(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;\n")]),
    "sc_intercepted": (CO, "intrinsic", [(SPUT, SPUT + "    invoke-static {v0}, Lkotlin/coroutines/intrinsics/IntrinsicsKt;->intercepted(Lkotlin/coroutines/Continuation;)Lkotlin/coroutines/Continuation;\n")]),
    "sc_no_probe": (CO, "intrinsic", [(PROBE_CO, "")]),
    "sc_monitor_inside_ok": (CO, "intrinsic", [("    .line 62\n    move-object v0, p0\n", "    .line 62\n    const-class v1, Lfx/kotlin/coroutines/CoroutinesKt;\n    monitor-enter v1\n    monitor-exit v1\n    move-object v0, p0\n")]),
    # The builder under a handler in a function without a machine (review amendment 1 (a)).
    "sc_in_try": (CO, "intrinsic", [("    .line 62\n    move-object v0, p0\n", "    .line 62\n    :try_start_zz\n    move-object v0, p0\n"),
                                   (PROBE_CO, PROBE_CO + "    :try_end_zz\n    .catchall {:try_start_zz .. :try_end_zz} :handler_zz\n"),
                                   ("    return-object v0\n", "    return-object v0\n\n    :handler_zz\n    move-exception v1\n    throw v1\n")]),
    # A monitor held across the region (review amendment 5).
    "sc_monitor_crossing": (CO, "intrinsic", [("    .registers 3\n", "    .registers 4\n"),
                                             ("    .line 62\n    move-object v0, p0\n", "    .line 62\n    const-class v2, Lfx/kotlin/coroutines/CoroutinesKt;\n    monitor-enter v2\n    move-object v0, p0\n"),
                                             ("    return-object v0\n", "    monitor-exit v2\n    return-object v0\n")]),
    # suspendCancellableCoroutine (CoroutinesXKt.await, .r8)
    "cc_s_after_result": (CX, "await", [("    :cond_27\n    return-object p0\n", "    :cond_27\n    invoke-virtual {v0}, Ljava/lang/Object;->hashCode()I\n    return-object p0\n")]),
    "cc_mode2": (CX, "await", [("    const/4 v2, 0x1\n", "    const/4 v2, 0x2\n")]),
    "cc_no_init_cancellability": (CX, "await", [(INITC, "")]),
    "cc_k_in_body": (CX, "await", [(REQ, REQ + "    invoke-virtual {p2}, Ljava/lang/Object;->hashCode()I\n")]),
    "cc_impl_member": (CX, "await", [(REQ, REQ + "    invoke-virtual {v0}, Lkotlinx/coroutines/CancellableContinuationImpl;->isActive()Z\n")]),
    # The body names the CCI role (review fixup r2): a cast of `s` to the implementation class
    # stored away, and a second `new CancellableContinuationImpl`.
    "cc_cast_impl": (CX, "await", [(REQ, REQ + "    check-cast v0, Lkotlinx/coroutines/CancellableContinuationImpl;\n    sput-object v0, Lfx/kotlin/coroutinesx/CoroutinesXKt;->heldImpl:Lkotlinx/coroutines/CancellableContinuationImpl;\n")]),
    "cc_second_cci": (CX, "await", [(REQ, REQ + "    new-instance v1, Lkotlinx/coroutines/CancellableContinuationImpl;\n    invoke-direct {v1, v0, v2}, Lkotlinx/coroutines/CancellableContinuationImpl;-><init>(Lkotlin/coroutines/Continuation;I)V\n")]),
    "cc_get_result_not_adjacent": (CX, "await", [(GETRES, GETRES.replace("    .line 191\n", "    invoke-virtual {p0}, Ljava/lang/Object;->hashCode()I\n    .line 191\n"))]),
}


def method_span(text, name):
    start = None
    for marker in (f" {name}(",):
        i = 0
        while True:
            i = text.find(".method ", i)
            if i < 0:
                break
            eol = text.find("\n", i)
            if marker in text[i:eol]:
                start = i
                break
            i = eol
    if start is None:
        raise SystemExit(f"method {name} not found")
    end = text.find(".end method", start)
    return start, end


def main():
    tmp = tempfile.mkdtemp(dir=os.environ.get("TMPDIR"))
    try:
        trees = {}
        for (variant, _cls) in {c[0] for c in CASES.values()}:
            out = os.path.join(tmp, variant)
            dex = os.path.join(ROOT, "fixtures", "dex", f"kotlin-{variant}.dex")
            subprocess.run(["java", "-cp", CP, "com.android.tools.smali.baksmali.Main", "d", dex, "-o", out], check=True)
            trees[variant] = out
        for case, ((variant, cls), method, edits) in sorted(CASES.items()):
            work = os.path.join(tmp, "case-" + case)
            shutil.copytree(trees[variant], work)
            path = os.path.join(work, cls)
            text = open(path, encoding="utf-8").read()
            s, e = method_span(text, method)
            body = text[s:e]
            for old, new in edits:
                if body.count(old) != 1:
                    raise SystemExit(f"{case}: replacement matches {body.count(old)} times: {old!r}")
                body = body.replace(old, new)
            open(path, "w", encoding="utf-8").write(text[:s] + body + text[e:])
            out = os.path.join(HERE, case + ".dex")
            subprocess.run(["java", "-cp", CP, "com.android.tools.smali.smali.Main", "a", "--api", "26", work, "-o", out], check=True)
            print(case, os.path.getsize(out))
    finally:
        shutil.rmtree(tmp, ignore_errors=True)


main()
