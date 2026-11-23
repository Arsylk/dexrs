.class public abstract Lc;
.super Lj6;
.source "r8-map-id-d7e70f5f5328aa3d107365cfdb4ad048c82b029c680380c58b027c143902cb4c"

# interfaces
.implements Lf1;
.implements Lw1;


# instance fields
.field public final d:Ll1;


# direct methods
.method public constructor <init>(Ll1;Z)V
    .registers 8

    .line 1
    invoke-direct {p0, p2}, Lj6;-><init>(Z)V

    .line 2
    .line 3
    .line 4
    sget-object p2, Lh1;->d:Lh1;

    .line 5
    .line 6
    invoke-interface {p1, p2}, Ll1;->b(Lk1;)Lj1;

    .line 7
    .line 8
    .line 9
    move-result-object p2

    .line 10
    check-cast p2, Lc6;

    .line 11
    .line 12
    sget-boolean v0, La3;->a:Z

    .line 13
    .line 14
    sget-wide v0, Lj6;->b:J

    .line 15
    .line 16
    sget-object v2, Lz6;->b:Lz6;

    .line 17
    .line 18
    if-nez p2, :cond_0

    .line 19
    .line 20
    sget-object p2, Li;->a:Lsun/misc/Unsafe;

    .line 21
    .line 22
    invoke-virtual {p2, p0, v0, v1, v2}, Lsun/misc/Unsafe;->putObjectVolatile(Ljava/lang/Object;JLjava/lang/Object;)V

    .line 23
    .line 24
    .line 25
    goto :goto_0

    .line 26
    :cond_0
    invoke-interface {p2}, Lc6;->start()Z

    .line 27
    .line 28
    .line 29
    invoke-interface {p2, p0}, Lc6;->m(Lc;)Lh0;

    .line 30
    .line 31
    .line 32
    move-result-object p2

    .line 33
    sget-object v3, Li;->a:Lsun/misc/Unsafe;

    .line 34
    .line 35
    invoke-virtual {v3, p0, v0, v1, p2}, Lsun/misc/Unsafe;->putObjectVolatile(Ljava/lang/Object;JLjava/lang/Object;)V

    .line 36
    .line 37
    .line 38
    invoke-virtual {p0}, Lj6;->C()Ljava/lang/Object;

    .line 39
    .line 40
    .line 41
    move-result-object v4

    .line 42
    instance-of v4, v4, Ls5;

    .line 43
    .line 44
    if-nez v4, :cond_1

    .line 45
    .line 46
    invoke-interface {p2}, Lo3;->b()V

    .line 47
    .line 48
    .line 49
    invoke-virtual {v3, p0, v0, v1, v2}, Lsun/misc/Unsafe;->putObjectVolatile(Ljava/lang/Object;JLjava/lang/Object;)V

    .line 50
    .line 51
    .line 52
    :cond_1
    :goto_0
    invoke-interface {p1, p0}, Ll1;->n(Ll1;)Ll1;

    .line 53
    .line 54
    .line 55
    move-result-object p1

    .line 56
    iput-object p1, p0, Lc;->d:Ll1;

    .line 57
    .line 58
    return-void
.end method


# virtual methods
.method public final E(Lb1;)V
    .registers 2

    .line 1
    iget-object p0, p0, Lc;->d:Ll1;

    .line 2
    .line 3
    invoke-static {p0, p1}, Ly7;->f(Ll1;Ljava/lang/Throwable;)V

    .line 4
    .line 5
    .line 6
    return-void
.end method

.method public I()Ljava/lang/String;
    .registers 4

    .line 1
    sget-boolean v0, La3;->a:Z

    .line 2
    .line 3
    const/4 v1, 0x0

    .line 4
    if-eqz v0, :cond_1

    .line 5
    .line 6
    sget-object v0, Lr1;->d:Lh1;

    .line 7
    .line 8
    iget-object v2, p0, Lc;->d:Ll1;

    .line 9
    .line 10
    invoke-interface {v2, v0}, Ll1;->b(Lk1;)Lj1;

    .line 11
    .line 12
    .line 13
    move-result-object v0

    .line 14
    check-cast v0, Lr1;

    .line 15
    .line 16
    if-eqz v0, :cond_1

    .line 17
    .line 18
    sget-object v1, Ls1;->d:Lh1;

    .line 19
    .line 20
    invoke-interface {v2, v1}, Ll1;->b(Lk1;)Lj1;

    .line 21
    .line 22
    .line 23
    move-result-object v1

    .line 24
    check-cast v1, Ls1;

    .line 25
    .line 26
    if-eqz v1, :cond_0

    .line 27
    .line 28
    iget-object v1, v1, Ls1;->c:Ljava/lang/String;

    .line 29
    .line 30
    goto :goto_0

    .line 31
    :cond_0
    const-string v1, "coroutine"

    .line 32
    .line 33
    :goto_0
    new-instance v2, Ljava/lang/StringBuilder;

    .line 34
    .line 35
    invoke-direct {v2, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 36
    .line 37
    .line 38
    const/16 v1, 0x23

    .line 39
    .line 40
    invoke-virtual {v2, v1}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;

    .line 41
    .line 42
    .line 43
    iget-wide v0, v0, Lr1;->c:J

    .line 44
    .line 45
    invoke-virtual {v2, v0, v1}, Ljava/lang/StringBuilder;->append(J)Ljava/lang/StringBuilder;

    .line 46
    .line 47
    .line 48
    invoke-virtual {v2}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 49
    .line 50
    .line 51
    move-result-object v1

    .line 52
    :cond_1
    if-nez v1, :cond_2

    .line 53
    .line 54
    invoke-super {p0}, Lj6;->I()Ljava/lang/String;

    .line 55
    .line 56
    .line 57
    move-result-object p0

    .line 58
    return-object p0

    .line 59
    :cond_2
    new-instance v0, Ljava/lang/StringBuilder;

    .line 60
    .line 61
    const-string v2, "\""

    .line 62
    .line 63
    invoke-direct {v0, v2}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 64
    .line 65
    .line 66
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 67
    .line 68
    .line 69
    const-string v1, "\":"

    .line 70
    .line 71
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 72
    .line 73
    .line 74
    invoke-super {p0}, Lj6;->I()Ljava/lang/String;

    .line 75
    .line 76
    .line 77
    move-result-object p0

    .line 78
    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 79
    .line 80
    .line 81
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 82
    .line 83
    .line 84
    move-result-object p0

    .line 85
    return-object p0
.end method

.method public final L(Ljava/lang/Object;)V
    .registers 6

    .line 1
    instance-of v0, p1, La1;

    .line 2
    .line 3
    if-eqz v0, :cond_1

    .line 4
    .line 5
    check-cast p1, La1;

    .line 6
    .line 7
    iget-object v0, p1, La1;->a:Ljava/lang/Throwable;

    .line 8
    .line 9
    sget-object v1, Li;->a:Lsun/misc/Unsafe;

    .line 10
    .line 11
    sget-wide v2, La1;->b:J

    .line 12
    .line 13
    invoke-virtual {v1, p1, v2, v3}, Lsun/misc/Unsafe;->getIntVolatile(Ljava/lang/Object;J)I

    .line 14
    .line 15
    .line 16
    move-result p1

    .line 17
    const/4 v1, 0x1

    .line 18
    if-eq p1, v1, :cond_0

    .line 19
    .line 20
    const/4 v1, 0x0

    .line 21
    :cond_0
    invoke-virtual {p0, v0, v1}, Lc;->T(Ljava/lang/Throwable;Z)V

    .line 22
    .line 23
    .line 24
    return-void

    .line 25
    :cond_1
    invoke-virtual {p0, p1}, Lc;->U(Ljava/lang/Object;)V

    .line 26
    .line 27
    .line 28
    return-void
.end method

.method public T(Ljava/lang/Throwable;Z)V
    .registers 3

    .line 1
    return-void
.end method

.method public U(Ljava/lang/Object;)V
    .registers 2

    .line 1
    return-void
.end method

.method public final V(Lz1;Lc;Lg5;)V
    .registers 6

    .line 1
    invoke-virtual {p1}, Ljava/lang/Enum;->ordinal()I

    .line 2
    .line 3
    .line 4
    move-result p1

    .line 5
    sget-object v0, Lc9;->a:Lc9;

    .line 6
    .line 7
    if-eqz p1, :cond_4

    .line 8
    .line 9
    const/4 v1, 0x1

    .line 10
    if-eq p1, v1, :cond_3

    .line 11
    .line 12
    const/4 v1, 0x2

    .line 13
    if-eq p1, v1, :cond_2

    .line 14
    .line 15
    const/4 v0, 0x3

    .line 16
    if-ne p1, v0, :cond_1

    .line 17
    .line 18
    :try_start_0
    iget-object p1, p0, Lc;->d:Ll1;

    .line 19
    .line 20
    const/4 v0, 0x0

    .line 21
    invoke-static {p1, v0}, Ly8;->o(Ll1;Ljava/lang/Object;)Ljava/lang/Object;

    .line 22
    .line 23
    .line 24
    move-result-object v0
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_1

    .line 25
    :try_start_1
    invoke-static {v1, p3}, Ly8;->a(ILjava/lang/Object;)V

    .line 26
    .line 27
    .line 28
    invoke-interface {p3, p2, p0}, Lg5;->c(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;

    .line 29
    .line 30
    .line 31
    move-result-object p2
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_0

    .line 32
    :try_start_2
    invoke-static {p1, v0}, Ly8;->j(Ll1;Ljava/lang/Object;)V
    :try_end_2
    .catchall {:try_start_2 .. :try_end_2} :catchall_1

    .line 33
    .line 34
    .line 35
    sget-object p1, Lx1;->b:Lx1;

    .line 36
    .line 37
    if-eq p2, p1, :cond_3

    .line 38
    .line 39
    invoke-virtual {p0, p2}, Lc;->j(Ljava/lang/Object;)V

    .line 40
    .line 41
    .line 42
    return-void

    .line 43
    :catchall_0
    move-exception p2

    .line 44
    :try_start_3
    invoke-static {p1, v0}, Ly8;->j(Ll1;Ljava/lang/Object;)V

    .line 45
    .line 46
    .line 47
    throw p2
    :try_end_3
    .catchall {:try_start_3 .. :try_end_3} :catchall_1

    .line 48
    :catchall_1
    move-exception p1

    .line 49
    instance-of p2, p1, Lj3;

    .line 50
    .line 51
    if-eqz p2, :cond_0

    .line 52
    .line 53
    check-cast p1, Lj3;

    .line 54
    .line 55
    iget-object p1, p1, Lj3;->b:Ljava/lang/Throwable;

    .line 56
    .line 57
    :cond_0
    invoke-static {p1}, Lw5;->c(Ljava/lang/Throwable;)Ll7;

    .line 58
    .line 59
    .line 60
    move-result-object p1

    .line 61
    invoke-virtual {p0, p1}, Lc;->j(Ljava/lang/Object;)V

    .line 62
    .line 63
    .line 64
    return-void

    .line 65
    :cond_1
    new-instance p0, Lb1;

    .line 66
    .line 67
    invoke-direct {p0}, Ljava/lang/RuntimeException;-><init>()V

    .line 68
    .line 69
    .line 70
    throw p0

    .line 71
    :cond_2
    check-cast p3, Lm;

    .line 72
    .line 73
    invoke-virtual {p3, p0, p2}, Lm;->e(Lf1;Ljava/lang/Object;)Lf1;

    .line 74
    .line 75
    .line 76
    move-result-object p0

    .line 77
    invoke-static {p0}, Ly8;->g(Lf1;)Lf1;

    .line 78
    .line 79
    .line 80
    move-result-object p0

    .line 81
    invoke-interface {p0, v0}, Lf1;->j(Ljava/lang/Object;)V

    .line 82
    .line 83
    .line 84
    :cond_3
    return-void

    .line 85
    :cond_4
    :try_start_4
    check-cast p3, Lm;

    .line 86
    .line 87
    invoke-virtual {p3, p0, p2}, Lm;->e(Lf1;Ljava/lang/Object;)Lf1;

    .line 88
    .line 89
    .line 90
    move-result-object p1

    .line 91
    invoke-static {p1}, Ly8;->g(Lf1;)Lf1;

    .line 92
    .line 93
    .line 94
    move-result-object p1

    .line 95
    invoke-static {p1, v0}, Lc3;->g(Lf1;Ljava/lang/Object;)V
    :try_end_4
    .catchall {:try_start_4 .. :try_end_4} :catchall_2

    .line 96
    .line 97
    .line 98
    return-void

    .line 99
    :catchall_2
    move-exception p1

    .line 100
    instance-of p2, p1, Lj3;

    .line 101
    .line 102
    if-eqz p2, :cond_5

    .line 103
    .line 104
    check-cast p1, Lj3;

    .line 105
    .line 106
    iget-object p1, p1, Lj3;->b:Ljava/lang/Throwable;

    .line 107
    .line 108
    :cond_5
    invoke-static {p1}, Lw5;->c(Ljava/lang/Throwable;)Ll7;

    .line 109
    .line 110
    .line 111
    move-result-object p2

    .line 112
    invoke-virtual {p0, p2}, Lc;->j(Ljava/lang/Object;)V

    .line 113
    .line 114
    .line 115
    throw p1
.end method

.method public final g()Ll1;
    .registers 1

    .line 1
    iget-object p0, p0, Lc;->d:Ll1;

    .line 2
    .line 3
    return-object p0
.end method

.method public final i()Ll1;
    .registers 1

    .line 1
    iget-object p0, p0, Lc;->d:Ll1;

    .line 2
    .line 3
    return-object p0
.end method

.method public final j(Ljava/lang/Object;)V
    .registers 4

    .line 1
    invoke-static {p1}, Lm7;->a(Ljava/lang/Object;)Ljava/lang/Throwable;

    .line 2
    .line 3
    .line 4
    move-result-object v0

    .line 5
    if-eqz v0, :cond_0

    .line 6
    .line 7
    new-instance p1, La1;

    .line 8
    .line 9
    const/4 v1, 0x0

    .line 10
    invoke-direct {p1, v0, v1}, La1;-><init>(Ljava/lang/Throwable;Z)V

    .line 11
    .line 12
    .line 13
    :cond_0
    invoke-virtual {p0, p1}, Lj6;->H(Ljava/lang/Object;)Ljava/lang/Object;

    .line 14
    .line 15
    .line 16
    move-result-object p1

    .line 17
    sget-object v0, Ly8;->c:Lp2;

    .line 18
    .line 19
    if-ne p1, v0, :cond_1

    .line 20
    .line 21
    return-void

    .line 22
    :cond_1
    invoke-virtual {p0, p1}, Lc;->t(Ljava/lang/Object;)V

    .line 23
    .line 24
    .line 25
    return-void
.end method
