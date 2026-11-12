# A final String field also stored outside the constructors (DEOBF 4.7, 4.3).
.class public final Lf/StrW;
.super Ljava/lang/Object;

.field final w:Ljava/lang/String;

.method public constructor <init>()V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    const-string v0, "W"
    iput-object v0, p0, Lf/StrW;->w:Ljava/lang/String;
    return-void
.end method

.method static set(Lf/StrW;)V
    .registers 2
    const-string v0, "X"
    iput-object v0, p0, Lf/StrW;->w:Ljava/lang/String;
    return-void
.end method
