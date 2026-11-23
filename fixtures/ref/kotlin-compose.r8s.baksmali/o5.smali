.class public final Lo5;
.super Ljava/lang/Object;
.source "r8-map-id-cfa12b1cfa6a89a702474cfdabc2d0b684279175217082a2835bd280ff9faaa4"


# instance fields
.field public a:I

.field public b:Lb1;

.field public c:Le;

.field public d:Lu1;

.field public e:I

.field public f:Lq3;

.field public g:Ls3;


# direct methods
.method public constructor <init>(Lb1;)V
    .registers 2

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    iput-object p1, p0, Lo5;->b:Lb1;

    .line 5
    .line 6
    return-void
.end method


# virtual methods
.method public final a()Z
    .registers 3

    .line 1
    iget-object v0, p0, Lo5;->b:Lb1;

    .line 2
    .line 3
    const/4 v1, 0x0

    .line 4
    if-eqz v0, :cond_0

    .line 5
    .line 6
    iget-object p0, p0, Lo5;->c:Le;

    .line 7
    .line 8
    if-eqz p0, :cond_0

    .line 9
    .line 10
    iget p0, p0, Le;->a:I

    .line 11
    .line 12
    const/high16 v0, -0x80000000

    .line 13
    .line 14
    if-eq p0, v0, :cond_0

    .line 15
    .line 16
    const/4 p0, 0x1

    .line 17
    return p0

    .line 18
    :cond_0
    return v1
.end method

.method public final b(Ljava/lang/Object;)I
    .registers 3

    .line 1
    iget-object v0, p0, Lo5;->b:Lb1;

    .line 2
    .line 3
    if-eqz v0, :cond_0

    .line 4
    .line 5
    invoke-virtual {v0, p0, p1}, Lb1;->k(Lo5;Ljava/lang/Object;)I

    .line 6
    .line 7
    .line 8
    move-result p0

    .line 9
    if-eqz p0, :cond_0

    .line 10
    .line 11
    return p0

    .line 12
    :cond_0
    const/4 p0, 0x1

    .line 13
    return p0
.end method

.method public final c()V
    .registers 3

    .line 1
    iget-object v0, p0, Lo5;->b:Lb1;

    .line 2
    .line 3
    if-eqz v0, :cond_0

    .line 4
    .line 5
    const/4 v1, 0x1

    .line 6
    iput-boolean v1, v0, Lb1;->o:Z

    .line 7
    .line 8
    :cond_0
    const/4 v0, 0x0

    .line 9
    iput-object v0, p0, Lo5;->b:Lb1;

    .line 10
    .line 11
    iput-object v0, p0, Lo5;->f:Lq3;

    .line 12
    .line 13
    iput-object v0, p0, Lo5;->g:Ls3;

    .line 14
    .line 15
    return-void
.end method

.method public final d(Z)V
    .registers 3

    .line 1
    iget v0, p0, Lo5;->a:I

    .line 2
    .line 3
    if-eqz p1, :cond_0

    .line 4
    .line 5
    or-int/lit8 v0, v0, 0x20

    .line 6
    .line 7
    iput v0, p0, Lo5;->a:I

    .line 8
    .line 9
    return-void

    .line 10
    :cond_0
    and-int/lit8 v0, v0, -0x21

    .line 11
    .line 12
    iput v0, p0, Lo5;->a:I

    .line 13
    .line 14
    return-void
.end method
