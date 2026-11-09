.class public final Lr8/Ok$P;
.super Lr8/NR;

# hink r7.g$d (OkHttp's PingRunnable): the outer instance is stored, then read inside the
# arguments of super(..), which d8 builds in statements before the call.

.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lr8/Ok;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x11
    name = "P"
.end annotation

.field public final d:Z
.field public final e:I
.field public final f:I
.field public final synthetic g:Lr8/Ok;

.method public constructor <init>(Lr8/Ok;ZII)V
    .registers 9
    iput-object p1, p0, Lr8/Ok$P;->g:Lr8/Ok;
    const/4 v0, 0x3
    new-array v0, v0, [Ljava/lang/Object;
    iget-object p1, p1, Lr8/Ok;->f:Ljava/lang/String;
    const/4 v1, 0x0
    aput-object p1, v0, v1
    invoke-static {p3}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;
    move-result-object p1
    const/4 v1, 0x1
    aput-object p1, v0, v1
    invoke-static {p4}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;
    move-result-object p1
    const/4 v1, 0x2
    aput-object p1, v0, v1
    const-string p1, "OkHttp %s ping %08x%08x"
    invoke-direct {p0, p1, v0}, Lr8/NR;-><init>(Ljava/lang/String;[Ljava/lang/Object;)V
    iput-boolean p2, p0, Lr8/Ok$P;->d:Z
    iput p3, p0, Lr8/Ok$P;->e:I
    iput p4, p0, Lr8/Ok$P;->f:I
    return-void
.end method

.method public final a()V
    .registers 3
    iget-object v0, p0, Lr8/Ok$P;->g:Lr8/Ok;
    iget-object v0, v0, Lr8/Ok;->f:Ljava/lang/String;
    invoke-virtual {v0}, Ljava/lang/String;->length()I
    return-void
.end method
