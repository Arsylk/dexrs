.class public final Lsg/Later;
.super Ljava/lang/Object;

.field static final I:Lsg/Later;
.field final t:[I

.method static constructor <clinit>()V
    .registers 4
    const/4 v0, 0x2
    new-array v0, v0, [I
    new-instance v1, Lsg/Later;
    invoke-direct {v1, v0}, Lsg/Later;-><init>([I)V
    sput-object v1, Lsg/Later;->I:Lsg/Later;
    const/4 v2, 0x0
    const/16 v3, 0x9
    aput v3, v0, v2
    return-void
.end method

.method constructor <init>([I)V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput-object p1, p0, Lsg/Later;->t:[I
    return-void
.end method
