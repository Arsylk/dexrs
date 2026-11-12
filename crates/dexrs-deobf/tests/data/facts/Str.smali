# Instance String fields (DEOBF 4.7): s is stored "S" by every construction (one constructor
# delegates through this(..)); t is stored differently by two constructors; u is read before
# its store in one of them.
.class public final Lf/Str;
.super Ljava/lang/Object;

.field final s:Ljava/lang/String;
.field final t:Ljava/lang/String;
.field final u:Ljava/lang/String;

.method public constructor <init>()V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    const-string v0, "S"
    iput-object v0, p0, Lf/Str;->s:Ljava/lang/String;
    const-string v0, "T1"
    iput-object v0, p0, Lf/Str;->t:Ljava/lang/String;
    const-string v0, "U"
    iput-object v0, p0, Lf/Str;->u:Ljava/lang/String;
    return-void
.end method

.method public constructor <init>(I)V
    .registers 2
    invoke-direct {p0}, Lf/Str;-><init>()V
    return-void
.end method

.method public constructor <init>(Z)V
    .registers 3
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    const-string v0, "S"
    iput-object v0, p0, Lf/Str;->s:Ljava/lang/String;
    const-string v0, "T2"
    iput-object v0, p0, Lf/Str;->t:Ljava/lang/String;
    iget-object v0, p0, Lf/Str;->u:Ljava/lang/String;
    const-string v0, "U"
    iput-object v0, p0, Lf/Str;->u:Ljava/lang/String;
    return-void
.end method

.method public get()Ljava/lang/String;
    .registers 2
    iget-object v0, p0, Lf/Str;->s:Ljava/lang/String;
    return-object v0
.end method
