.class public final Lv3;
.super Ljava/lang/Object;
.source "r8-map-id-cfa12b1cfa6a89a702474cfdabc2d0b684279175217082a2835bd280ff9faaa4"

# interfaces
.implements Ljava/util/Iterator;
.implements Lb3;


# instance fields
.field public a:I

.field public final b:Lc6;

.field public final synthetic c:Lx3;


# direct methods
.method public constructor <init>(Lx3;)V
    .registers 4

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    iput-object p1, p0, Lv3;->c:Lx3;

    .line 5
    .line 6
    const/4 v0, -0x1

    .line 7
    iput v0, p0, Lv3;->a:I

    .line 8
    .line 9
    new-instance v0, Lc6;

    .line 10
    .line 11
    invoke-direct {v0}, Ljava/lang/Object;-><init>()V

    .line 12
    .line 13
    .line 14
    new-instance v1, Lu3;

    .line 15
    .line 16
    invoke-direct {v1, p1, p0, v0}, Lu3;-><init>(Lx3;Lv3;Lc1;)V

    .line 17
    .line 18
    .line 19
    iput-object v0, v1, Lu3;->k:Ljava/lang/Object;

    .line 20
    .line 21
    iput-object v1, v0, Lc6;->c:Lc1;

    .line 22
    .line 23
    iput-object v0, p0, Lv3;->b:Lc6;

    .line 24
    .line 25
    return-void
.end method


# virtual methods
.method public final hasNext()Z
    .registers 1

    .line 1
    iget-object p0, p0, Lv3;->b:Lc6;

    .line 2
    .line 3
    invoke-virtual {p0}, Lc6;->hasNext()Z

    .line 4
    .line 5
    .line 6
    move-result p0

    .line 7
    return p0
.end method

.method public final next()Ljava/lang/Object;
    .registers 1

    .line 1
    iget-object p0, p0, Lv3;->b:Lc6;

    .line 2
    .line 3
    invoke-virtual {p0}, Lc6;->next()Ljava/lang/Object;

    .line 4
    .line 5
    .line 6
    move-result-object p0

    .line 7
    return-object p0
.end method

.method public final remove()V
    .registers 4

    .line 1
    iget v0, p0, Lv3;->a:I

    .line 2
    .line 3
    const/4 v1, -0x1

    .line 4
    if-eq v0, v1, :cond_0

    .line 5
    .line 6
    iget-object v2, p0, Lv3;->c:Lx3;

    .line 7
    .line 8
    invoke-virtual {v2, v0}, Lx3;->j(I)V

    .line 9
    .line 10
    .line 11
    iput v1, p0, Lv3;->a:I

    .line 12
    .line 13
    :cond_0
    return-void
.end method
