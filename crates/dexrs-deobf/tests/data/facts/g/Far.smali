# Fields an unscanned method of package f can and cannot access (DEOBF 4.1).
.class public final Lg/Far;
.super Ljava/lang/Object;

.field private static final P:I = 0x3
.field private static Q:Ljava/lang/String;
.field public static final PUB:I = 0x4
.field static final PKG:I = 0x5

.method static constructor <clinit>()V
    .registers 1
    const-string v0, "q"
    sput-object v0, Lg/Far;->Q:Ljava/lang/String;
    return-void
.end method
