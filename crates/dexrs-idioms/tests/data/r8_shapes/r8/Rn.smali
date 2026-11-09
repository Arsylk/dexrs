.class public Lr8/Rn;
.super Ljava/lang/Thread;

# A method of the program named like the prologue pass's helper (dex-rs output compiled and
# decompiled again): the helper takes the next free name.
.method private static dexrs$arg(Ljava/lang/String;)Ljava/lang/String;
    .registers 1
    return-object p0
.end method

.method public static log()V
    .registers 0
    return-void
.end method

.method public static use()Ljava/lang/String;
    .registers 1
    const-string v0, "rn"
    invoke-static {v0}, Lr8/Rn;->dexrs$arg(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public constructor <init>(Ljava/lang/String;)V
    .registers 3
    if-nez p1, :nonnull
    invoke-static {}, Lr8/Rn;->log()V
    const-string v0, "none"
    goto :call
    :nonnull
    invoke-virtual {p1}, Ljava/lang/String;->trim()Ljava/lang/String;
    move-result-object v0
    :call
    invoke-direct {p0, v0}, Ljava/lang/Thread;-><init>(Ljava/lang/String;)V
    return-void
.end method
