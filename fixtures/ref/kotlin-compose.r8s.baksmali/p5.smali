.class public final Lp5;
.super Ljava/lang/Object;
.source "r8-map-id-cfa12b1cfa6a89a702474cfdabc2d0b684279175217082a2835bd280ff9faaa4"


# instance fields
.field public final a:Ljava/lang/Object;


# direct methods
.method public constructor <init>()V
    .registers 3

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    sget-object v0, Ly5;->a:[J

    .line 5
    .line 6
    new-instance v0, Ls3;

    .line 7
    .line 8
    const/4 v1, 0x6

    .line 9
    invoke-direct {v0, v1}, Ls3;-><init>(I)V

    .line 10
    .line 11
    .line 12
    iput-object v0, p0, Lp5;->a:Ljava/lang/Object;

    .line 13
    .line 14
    return-void
.end method

.method public constructor <init>(Ljava/lang/Exception;)V
    .registers 2

    .line 15
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 16
    iput-object p1, p0, Lp5;->a:Ljava/lang/Object;

    return-void
.end method


# virtual methods
.method public final a(Lo5;Ljava/lang/Object;)V
    .registers 7

    .line 1
    iget-object p0, p0, Lp5;->a:Ljava/lang/Object;

    .line 2
    .line 3
    check-cast p0, Ls3;

    .line 4
    .line 5
    invoke-virtual {p0, p2}, Ls3;->c(Ljava/lang/Object;)I

    .line 6
    .line 7
    .line 8
    move-result v0

    .line 9
    if-gez v0, :cond_0

    .line 10
    .line 11
    const/4 v1, 0x1

    .line 12
    goto :goto_0

    .line 13
    :cond_0
    const/4 v1, 0x0

    .line 14
    :goto_0
    if-eqz v1, :cond_1

    .line 15
    .line 16
    const/4 v2, 0x0

    .line 17
    goto :goto_1

    .line 18
    :cond_1
    iget-object v2, p0, Ls3;->c:[Ljava/lang/Object;

    .line 19
    .line 20
    aget-object v2, v2, v0

    .line 21
    .line 22
    :goto_1
    if-eqz v2, :cond_4

    .line 23
    .line 24
    instance-of v3, v2, Lx3;

    .line 25
    .line 26
    if-eqz v3, :cond_2

    .line 27
    .line 28
    move-object v3, v2

    .line 29
    check-cast v3, Lx3;

    .line 30
    .line 31
    invoke-virtual {v3, p1}, Lx3;->a(Ljava/lang/Object;)Z

    .line 32
    .line 33
    .line 34
    goto :goto_2

    .line 35
    :cond_2
    if-eq v2, p1, :cond_3

    .line 36
    .line 37
    new-instance v3, Lx3;

    .line 38
    .line 39
    invoke-direct {v3}, Lx3;-><init>()V

    .line 40
    .line 41
    .line 42
    invoke-virtual {v3, v2}, Lx3;->a(Ljava/lang/Object;)Z

    .line 43
    .line 44
    .line 45
    invoke-virtual {v3, p1}, Lx3;->a(Ljava/lang/Object;)Z

    .line 46
    .line 47
    .line 48
    move-object p1, v3

    .line 49
    goto :goto_3

    .line 50
    :cond_3
    :goto_2
    move-object p1, v2

    .line 51
    :cond_4
    :goto_3
    if-eqz v1, :cond_5

    .line 52
    .line 53
    not-int v0, v0

    .line 54
    iget-object v1, p0, Ls3;->b:[Ljava/lang/Object;

    .line 55
    .line 56
    aput-object p2, v1, v0

    .line 57
    .line 58
    iget-object p0, p0, Ls3;->c:[Ljava/lang/Object;

    .line 59
    .line 60
    aput-object p1, p0, v0

    .line 61
    .line 62
    return-void

    .line 63
    :cond_5
    iget-object p0, p0, Ls3;->c:[Ljava/lang/Object;

    .line 64
    .line 65
    aput-object p1, p0, v0

    .line 66
    .line 67
    return-void
.end method

.method public final b(Ljava/lang/Object;Ljava/lang/Object;)Z
    .registers 5

    .line 1
    iget-object p0, p0, Lp5;->a:Ljava/lang/Object;

    .line 2
    .line 3
    check-cast p0, Ls3;

    .line 4
    .line 5
    invoke-virtual {p0, p1}, Ls3;->d(Ljava/lang/Object;)Ljava/lang/Object;

    .line 6
    .line 7
    .line 8
    move-result-object v0

    .line 9
    if-eqz v0, :cond_2

    .line 10
    .line 11
    instance-of v1, v0, Lx3;

    .line 12
    .line 13
    if-eqz v1, :cond_1

    .line 14
    .line 15
    check-cast v0, Lx3;

    .line 16
    .line 17
    invoke-virtual {v0, p2}, Lx3;->i(Ljava/lang/Object;)Z

    .line 18
    .line 19
    .line 20
    move-result p2

    .line 21
    if-eqz p2, :cond_0

    .line 22
    .line 23
    invoke-virtual {v0}, Lx3;->g()Z

    .line 24
    .line 25
    .line 26
    move-result v0

    .line 27
    if-eqz v0, :cond_0

    .line 28
    .line 29
    invoke-virtual {p0, p1}, Ls3;->f(Ljava/lang/Object;)V

    .line 30
    .line 31
    .line 32
    :cond_0
    return p2

    .line 33
    :cond_1
    invoke-virtual {v0, p2}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z

    .line 34
    .line 35
    .line 36
    move-result p2

    .line 37
    if-eqz p2, :cond_2

    .line 38
    .line 39
    invoke-virtual {p0, p1}, Ls3;->f(Ljava/lang/Object;)V

    .line 40
    .line 41
    .line 42
    const/4 p0, 0x1

    .line 43
    return p0

    .line 44
    :cond_2
    const/4 p0, 0x0

    .line 45
    return p0
.end method
