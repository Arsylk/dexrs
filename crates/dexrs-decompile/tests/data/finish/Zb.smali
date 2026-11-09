# Zb, Zc, Zd, Ze, Zf: a bridge whose target the class inherits (docs/DECOMPILE.md §9).
# kotlinc compiles `open class Zb { open fun compare(a: String, b: String): Int }` and
# `class Zc : Zb(), Comparator<String>` into Zc's bridge compare(Object, Object) calling
# compare(String, String) through invoke-virtual on itself, which resolves to Zb's. javac
# regenerates that bridge from `class Zc extends Zb implements Comparator<String> {}`, so it
# is hidden; printed narrowed, `compare(String, String)` would override Zb's and call
# itself. Zd is the same method without the bridge flag: it keeps its erased form. Ze
# declares the target final and Zf bridges to it.
.class public Lt/Zb;
.super Ljava/lang/Object;
.source "SourceFile"

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public compare(Ljava/lang/String;Ljava/lang/String;)I
    .registers 5
    invoke-virtual {p1}, Ljava/lang/String;->length()I
    move-result v0
    invoke-virtual {p2}, Ljava/lang/String;->length()I
    move-result v1
    sub-int/2addr v0, v1
    return v0
.end method
