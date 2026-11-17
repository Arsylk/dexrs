.class public final Lsg/Twice;
.super Ljava/lang/Object;

.field static final I:Lsg/Twice;
.field final n:I

.method static constructor <clinit>()V
    .registers 2
    new-instance v0, Lsg/Twice;
    const/4 v1, 0x7
    invoke-direct {v0, v1}, Lsg/Twice;-><init>(I)V
    sput-object v0, Lsg/Twice;->I:Lsg/Twice;
    return-void
.end method

.method constructor <init>(I)V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput p1, p0, Lsg/Twice;->n:I
    return-void
.end method

.method public static reset()V
    .registers 2
    new-instance v0, Lsg/Twice;
    const/16 v1, 0x8
    invoke-direct {v0, v1}, Lsg/Twice;-><init>(I)V
    sput-object v0, Lsg/Twice;->I:Lsg/Twice;
    return-void
.end method
