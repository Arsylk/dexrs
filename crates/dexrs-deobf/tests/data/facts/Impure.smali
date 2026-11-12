.class public final Lf/Impure;
.super Ljava/lang/Object;

.field static T:J

.method static constructor <clinit>()V
    .registers 2
    invoke-static {}, Landroid/os/SystemClock;->uptimeMillis()J
    move-result-wide v0
    sput-wide v0, Lf/Impure;->T:J
    return-void
.end method

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method
