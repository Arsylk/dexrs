.class public final Lh;
.super Lo0;
.source "r8-map-id-3a9608421780c6214a00d293461f042fc8e04e74ab211a8b734684faa6908310"

# interfaces
.implements Lc0;


# instance fields
.field public b:I

.field public c:Z

.field public synthetic d:Lt0;

.field public final synthetic e:I


# direct methods
.method public constructor <init>(ILc;)V
    .registers 3

    .line 1
    iput p1, p0, Lh;->e:I

    .line 2
    .line 3
    invoke-direct {p0, p2}, Ln0;-><init>(Lc;)V

    .line 4
    .line 5
    .line 6
    return-void
.end method


# virtual methods
.method public final d(Ljava/lang/Object;La;)Ljava/lang/Object;
    .registers 3

    .line 1
    check-cast p1, Lt0;

    .line 2
    .line 3
    invoke-virtual {p0, p1, p2}, Lh;->g(Ljava/lang/Object;Lc;)Lc;

    .line 4
    .line 5
    .line 6
    move-result-object p0

    .line 7
    check-cast p0, Lh;

    .line 8
    .line 9
    sget-object p1, La1;->a:La1;

    .line 10
    .line 11
    invoke-virtual {p0, p1}, Lh;->h(Ljava/lang/Object;)Ljava/lang/Object;

    .line 12
    .line 13
    .line 14
    move-result-object p0

    .line 15
    return-object p0
.end method

.method public final g(Ljava/lang/Object;Lc;)Lc;
    .registers 4

    .line 1
    new-instance v0, Lh;

    .line 2
    .line 3
    iget p0, p0, Lh;->e:I

    .line 4
    .line 5
    invoke-direct {v0, p0, p2}, Lh;-><init>(ILc;)V

    .line 6
    .line 7
    .line 8
    check-cast p1, Lt0;

    .line 9
    .line 10
    iput-object p1, v0, Lh;->d:Lt0;

    .line 11
    .line 12
    return-object v0
.end method

.method public final h(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 6

    .line 1
    iget-object v0, p0, Lh;->d:Lt0;

    .line 2
    .line 3
    iget-boolean v1, p0, Lh;->c:Z

    .line 4
    .line 5
    const/4 v2, 0x1

    .line 6
    if-eqz v1, :cond_1

    .line 7
    .line 8
    if-ne v1, v2, :cond_0

    .line 9
    .line 10
    iget v1, p0, Lh;->b:I

    .line 11
    .line 12
    invoke-static {p1}, Lw0;->c(Ljava/lang/Object;)V

    .line 13
    .line 14
    .line 15
    goto :goto_0

    .line 16
    :cond_0
    new-instance p0, Ljava/lang/IllegalStateException;

    .line 17
    .line 18
    const-string p1, "call to \'resume\' before \'invoke\' with coroutine"

    .line 19
    .line 20
    invoke-direct {p0, p1}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    .line 21
    .line 22
    .line 23
    throw p0

    .line 24
    :cond_1
    invoke-static {p1}, Lw0;->c(Ljava/lang/Object;)V

    .line 25
    .line 26
    .line 27
    iget v1, p0, Lh;->e:I

    .line 28
    .line 29
    :goto_0
    if-lez v1, :cond_2

    .line 30
    .line 31
    add-int/lit8 p1, v1, -0x1

    .line 32
    .line 33
    new-instance v3, Ljava/lang/Integer;

    .line 34
    .line 35
    invoke-direct {v3, v1}, Ljava/lang/Integer;-><init>(I)V

    .line 36
    .line 37
    .line 38
    iput-object v0, p0, Lh;->d:Lt0;

    .line 39
    .line 40
    iput p1, p0, Lh;->b:I

    .line 41
    .line 42
    iput-boolean v2, p0, Lh;->c:Z

    .line 43
    .line 44
    invoke-virtual {v0, v3, p0}, Lt0;->d(Ljava/lang/Integer;Lo0;)V

    .line 45
    .line 46
    .line 47
    sget-object p0, Le;->a:Le;

    .line 48
    .line 49
    return-object p0

    .line 50
    :cond_2
    sget-object p0, La1;->a:La1;

    .line 51
    .line 52
    return-object p0
.end method
