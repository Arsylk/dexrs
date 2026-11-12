# DEOBF 4.5: static { try { ext(); Y = "b"; } catch (Throwable t) { } } - the unmodelled ext()
# has a handler that completes normally, so the prefix ends before it and Y is not recorded.
.class public final Lf/Guard;
.super Ljava/lang/Object;

.field static Y:Ljava/lang/String;

.method static constructor <clinit>()V
    .registers 2
    :try_start
    invoke-static {}, Lf/Guard;->ext()V
    const-string v0, "b"
    sput-object v0, Lf/Guard;->Y:Ljava/lang/String;
    :try_end
    .catch Ljava/lang/Throwable; {:try_start .. :try_end} :handler
    return-void
    :handler
    move-exception v1
    return-void
.end method

.method static native ext()V
.end method
