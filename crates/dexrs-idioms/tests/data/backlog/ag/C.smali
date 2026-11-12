.class public Lag/C;
.super Lag/Base;

# The overloaded call with a null argument runs before the argument, which has an effect: the
# prologue moves both into a dexrs$arg helper, where `H.over(null)` would be ambiguous.
.method public constructor <init>()V
    .registers 2
    const/4 v0, 0x0
    invoke-static {v0}, Lag/H;->over(Ljava/lang/String;)V
    const-string v0, "x"
    invoke-static {v0}, Lag/H;->make(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v0
    invoke-direct {p0, v0}, Lag/Base;-><init>(Ljava/lang/String;)V
    return-void
.end method
