.class public final Le0;
.super Ljava/lang/Object;
.source "r8-map-id-51b7c2a698360ed2c7c4ff0c103159230dddd74318da3a5b414e75911d2d71d2"

# interfaces
.implements Lu1;
.implements Lv1;
.implements Lw1;


# instance fields
.field public final a:I

.field public final b:Z

.field public c:Ljava/lang/Object;

.field public d:Lo5;

.field public e:Ljava/util/ArrayList;


# direct methods
.method public constructor <init>(IZLjava/lang/Object;)V
    .registers 4

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    iput p1, p0, Le0;->a:I

    .line 5
    .line 6
    iput-boolean p2, p0, Le0;->b:Z

    .line 7
    .line 8
    iput-object p3, p0, Le0;->c:Ljava/lang/Object;

    .line 9
    .line 10
    return-void
.end method


# virtual methods
.method public final bridge synthetic b(Lp2;Lx0;Ljava/lang/Integer;)Ljava/lang/Object;
    .registers 4

    .line 1
    invoke-virtual {p3}, Ljava/lang/Number;->intValue()I

    .line 2
    .line 3
    .line 4
    move-result p3

    .line 5
    invoke-virtual {p0, p1, p2, p3}, Le0;->c(Lp2;Lu0;I)Ljava/lang/Object;

    .line 6
    .line 7
    .line 8
    move-result-object p0

    .line 9
    return-object p0
.end method

.method public final c(Lp2;Lu0;I)Ljava/lang/Object;
    .registers 7

    .line 1
    check-cast p2, Lx0;

    .line 2
    .line 3
    iget v0, p0, Le0;->a:I

    .line 4
    .line 5
    invoke-virtual {p2, v0}, Lx0;->D(I)Lx0;

    .line 6
    .line 7
    .line 8
    invoke-virtual {p0, p2}, Le0;->d(Lu0;)V

    .line 9
    .line 10
    .line 11
    invoke-virtual {p2, p0}, Lx0;->c(Ljava/lang/Object;)Z

    .line 12
    .line 13
    .line 14
    move-result v0

    .line 15
    const/4 v1, 0x1

    .line 16
    if-eqz v0, :cond_0

    .line 17
    .line 18
    const/4 v0, 0x2

    .line 19
    invoke-static {v0, v1}, Lf;->a(II)I

    .line 20
    .line 21
    .line 22
    move-result v0

    .line 23
    goto :goto_0

    .line 24
    :cond_0
    invoke-static {v1, v1}, Lf;->a(II)I

    .line 25
    .line 26
    .line 27
    move-result v0

    .line 28
    :goto_0
    or-int/2addr v0, p3

    .line 29
    iget-object v1, p0, Le0;->c:Ljava/lang/Object;

    .line 30
    .line 31
    const/4 v2, 0x3

    .line 32
    invoke-static {v2, v1}, Lk7;->b(ILjava/lang/Object;)V

    .line 33
    .line 34
    .line 35
    check-cast v1, Lv1;

    .line 36
    .line 37
    invoke-static {v0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    .line 38
    .line 39
    .line 40
    move-result-object v0

    .line 41
    invoke-interface {v1, p1, p2, v0}, Lv1;->b(Lp2;Lx0;Ljava/lang/Integer;)Ljava/lang/Object;

    .line 42
    .line 43
    .line 44
    move-result-object v0

    .line 45
    invoke-virtual {p2}, Lx0;->k()Lo5;

    .line 46
    .line 47
    .line 48
    move-result-object p2

    .line 49
    if-eqz p2, :cond_1

    .line 50
    .line 51
    new-instance v1, Ld0;

    .line 52
    .line 53
    invoke-direct {v1, p0, p1, p3}, Ld0;-><init>(Le0;Lp2;I)V

    .line 54
    .line 55
    .line 56
    iput-object v1, p2, Lo5;->d:Lu1;

    .line 57
    .line 58
    :cond_1
    return-object v0
.end method

.method public final d(Lu0;)V
    .registers 6

    .line 1
    iget-boolean v0, p0, Le0;->b:Z

    .line 2
    .line 3
    if-eqz v0, :cond_4

    .line 4
    .line 5
    check-cast p1, Lx0;

    .line 6
    .line 7
    invoke-virtual {p1}, Lx0;->o()Lo5;

    .line 8
    .line 9
    .line 10
    move-result-object p1

    .line 11
    if-eqz p1, :cond_4

    .line 12
    .line 13
    iget v0, p1, Lo5;->a:I

    .line 14
    .line 15
    or-int/lit8 v0, v0, 0x1

    .line 16
    .line 17
    iput v0, p1, Lo5;->a:I

    .line 18
    .line 19
    iget-object v0, p0, Le0;->d:Lo5;

    .line 20
    .line 21
    if-eqz v0, :cond_3

    .line 22
    .line 23
    invoke-virtual {v0}, Lo5;->a()Z

    .line 24
    .line 25
    .line 26
    move-result v1

    .line 27
    if-eqz v1, :cond_3

    .line 28
    .line 29
    if-eq v0, p1, :cond_3

    .line 30
    .line 31
    iget-object v0, v0, Lo5;->c:Le;

    .line 32
    .line 33
    iget-object v1, p1, Lo5;->c:Le;

    .line 34
    .line 35
    invoke-static {v0, v1}, Lm2;->a(Ljava/lang/Object;Ljava/lang/Object;)Z

    .line 36
    .line 37
    .line 38
    move-result v0

    .line 39
    if-nez v0, :cond_3

    .line 40
    .line 41
    iget-object v0, p0, Le0;->e:Ljava/util/ArrayList;

    .line 42
    .line 43
    if-nez v0, :cond_0

    .line 44
    .line 45
    new-instance v0, Ljava/util/ArrayList;

    .line 46
    .line 47
    invoke-direct {v0}, Ljava/util/ArrayList;-><init>()V

    .line 48
    .line 49
    .line 50
    iput-object v0, p0, Le0;->e:Ljava/util/ArrayList;

    .line 51
    .line 52
    invoke-virtual {v0, p1}, Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z

    .line 53
    .line 54
    .line 55
    return-void

    .line 56
    :cond_0
    invoke-virtual {v0}, Ljava/util/ArrayList;->size()I

    .line 57
    .line 58
    .line 59
    move-result p0

    .line 60
    const/4 v1, 0x0

    .line 61
    :goto_0
    if-ge v1, p0, :cond_2

    .line 62
    .line 63
    invoke-virtual {v0, v1}, Ljava/util/ArrayList;->get(I)Ljava/lang/Object;

    .line 64
    .line 65
    .line 66
    move-result-object v2

    .line 67
    check-cast v2, Lo5;

    .line 68
    .line 69
    if-eqz v2, :cond_1

    .line 70
    .line 71
    invoke-virtual {v2}, Lo5;->a()Z

    .line 72
    .line 73
    .line 74
    move-result v3

    .line 75
    if-eqz v3, :cond_1

    .line 76
    .line 77
    if-eq v2, p1, :cond_1

    .line 78
    .line 79
    iget-object v2, v2, Lo5;->c:Le;

    .line 80
    .line 81
    iget-object v3, p1, Lo5;->c:Le;

    .line 82
    .line 83
    invoke-static {v2, v3}, Lm2;->a(Ljava/lang/Object;Ljava/lang/Object;)Z

    .line 84
    .line 85
    .line 86
    move-result v2

    .line 87
    if-nez v2, :cond_1

    .line 88
    .line 89
    add-int/lit8 v1, v1, 0x1

    .line 90
    .line 91
    goto :goto_0

    .line 92
    :cond_1
    invoke-virtual {v0, v1, p1}, Ljava/util/ArrayList;->set(ILjava/lang/Object;)Ljava/lang/Object;

    .line 93
    .line 94
    .line 95
    return-void

    .line 96
    :cond_2
    invoke-virtual {v0, p1}, Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z

    .line 97
    .line 98
    .line 99
    return-void

    .line 100
    :cond_3
    iput-object p1, p0, Le0;->d:Lo5;

    .line 101
    .line 102
    :cond_4
    return-void
.end method

.method public final f(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 6

    .line 1
    check-cast p1, Lu0;

    .line 2
    .line 3
    check-cast p2, Ljava/lang/Number;

    .line 4
    .line 5
    invoke-virtual {p2}, Ljava/lang/Number;->intValue()I

    .line 6
    .line 7
    .line 8
    move-result p2

    .line 9
    check-cast p1, Lx0;

    .line 10
    .line 11
    iget v0, p0, Le0;->a:I

    .line 12
    .line 13
    invoke-virtual {p1, v0}, Lx0;->D(I)Lx0;

    .line 14
    .line 15
    .line 16
    invoke-virtual {p0, p1}, Le0;->d(Lu0;)V

    .line 17
    .line 18
    .line 19
    invoke-virtual {p1, p0}, Lx0;->c(Ljava/lang/Object;)Z

    .line 20
    .line 21
    .line 22
    move-result v0

    .line 23
    const/4 v1, 0x0

    .line 24
    const/4 v2, 0x2

    .line 25
    if-eqz v0, :cond_0

    .line 26
    .line 27
    invoke-static {v2, v1}, Lf;->a(II)I

    .line 28
    .line 29
    .line 30
    move-result v0

    .line 31
    goto :goto_0

    .line 32
    :cond_0
    const/4 v0, 0x1

    .line 33
    invoke-static {v0, v1}, Lf;->a(II)I

    .line 34
    .line 35
    .line 36
    move-result v0

    .line 37
    :goto_0
    or-int/2addr p2, v0

    .line 38
    iget-object v0, p0, Le0;->c:Ljava/lang/Object;

    .line 39
    .line 40
    invoke-static {v2, v0}, Lk7;->b(ILjava/lang/Object;)V

    .line 41
    .line 42
    .line 43
    check-cast v0, Lu1;

    .line 44
    .line 45
    invoke-static {p2}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    .line 46
    .line 47
    .line 48
    move-result-object p2

    .line 49
    invoke-interface {v0, p1, p2}, Lu1;->f(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;

    .line 50
    .line 51
    .line 52
    move-result-object p2

    .line 53
    invoke-virtual {p1}, Lx0;->k()Lo5;

    .line 54
    .line 55
    .line 56
    move-result-object p1

    .line 57
    if-eqz p1, :cond_1

    .line 58
    .line 59
    invoke-static {v2, p0}, Lk7;->b(ILjava/lang/Object;)V

    .line 60
    .line 61
    .line 62
    iput-object p0, p1, Lo5;->d:Lu1;

    .line 63
    .line 64
    :cond_1
    return-object p2
.end method
