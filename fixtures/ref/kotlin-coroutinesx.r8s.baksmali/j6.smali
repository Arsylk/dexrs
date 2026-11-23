.class public abstract Lj6;
.super Ljava/lang/Object;
.source "r8-map-id-c36f7910e5e738832dce490d4d50e433989151838492bd7b0a401d8ae62e9110"

# interfaces
.implements Lc6;


# static fields
.field public static final synthetic b:J

.field public static final synthetic c:J


# instance fields
.field private volatile synthetic _parentHandle$volatile:Ljava/lang/Object;

.field private volatile synthetic _state$volatile:Ljava/lang/Object;


# direct methods
.method static constructor <clinit>()V
    .registers 4

    .line 1
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 2
    .line 3
    const-class v1, Lj6;

    .line 4
    .line 5
    const-string v2, "_state$volatile"

    .line 6
    .line 7
    invoke-virtual {v1, v2}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;

    .line 8
    .line 9
    .line 10
    move-result-object v2

    .line 11
    invoke-virtual {v0, v2}, Lsun/misc/Unsafe;->objectFieldOffset(Ljava/lang/reflect/Field;)J

    .line 12
    .line 13
    .line 14
    move-result-wide v2

    .line 15
    sput-wide v2, Lj6;->c:J

    .line 16
    .line 17
    const-string v2, "_parentHandle$volatile"

    .line 18
    .line 19
    invoke-virtual {v1, v2}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;

    .line 20
    .line 21
    .line 22
    move-result-object v1

    .line 23
    invoke-virtual {v0, v1}, Lsun/misc/Unsafe;->objectFieldOffset(Ljava/lang/reflect/Field;)J

    .line 24
    .line 25
    .line 26
    move-result-wide v0

    .line 27
    sput-wide v0, Lj6;->b:J

    .line 28
    .line 29
    return-void
.end method

.method public constructor <init>(Z)V
    .registers 2

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    if-eqz p1, :cond_0

    .line 5
    .line 6
    sget-object p1, Ly8;->h:Ls3;

    .line 7
    .line 8
    goto :goto_0

    .line 9
    :cond_0
    sget-object p1, Ly8;->g:Ls3;

    .line 10
    .line 11
    :goto_0
    iput-object p1, p0, Lj6;->_state$volatile:Ljava/lang/Object;

    .line 12
    .line 13
    return-void
.end method

.method public static J(Lo6;)Li0;
    .registers 2

    .line 1
    :goto_0
    invoke-virtual {p0}, Lo6;->k()Z

    .line 2
    .line 3
    .line 4
    move-result v0

    .line 5
    if-eqz v0, :cond_0

    .line 6
    .line 7
    invoke-virtual {p0}, Lo6;->j()Lo6;

    .line 8
    .line 9
    .line 10
    move-result-object p0

    .line 11
    goto :goto_0

    .line 12
    :cond_0
    invoke-virtual {p0}, Lo6;->i()Lo6;

    .line 13
    .line 14
    .line 15
    move-result-object p0

    .line 16
    invoke-virtual {p0}, Lo6;->k()Z

    .line 17
    .line 18
    .line 19
    move-result v0

    .line 20
    if-nez v0, :cond_0

    .line 21
    .line 22
    instance-of v0, p0, Li0;

    .line 23
    .line 24
    if-eqz v0, :cond_1

    .line 25
    .line 26
    check-cast p0, Li0;

    .line 27
    .line 28
    return-object p0

    .line 29
    :cond_1
    instance-of v0, p0, Lx6;

    .line 30
    .line 31
    if-eqz v0, :cond_0

    .line 32
    .line 33
    const/4 p0, 0x0

    .line 34
    return-object p0
.end method

.method public static Q(Ljava/lang/Object;)Ljava/lang/String;
    .registers 5

    .line 1
    instance-of v0, p0, Li6;

    .line 2
    .line 3
    const-string v1, "Active"

    .line 4
    .line 5
    if-eqz v0, :cond_2

    .line 6
    .line 7
    check-cast p0, Li6;

    .line 8
    .line 9
    invoke-virtual {p0}, Li6;->e()Z

    .line 10
    .line 11
    .line 12
    move-result v0

    .line 13
    if-eqz v0, :cond_0

    .line 14
    .line 15
    const-string p0, "Cancelling"

    .line 16
    .line 17
    return-object p0

    .line 18
    :cond_0
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 19
    .line 20
    sget-wide v2, Li6;->d:J

    .line 21
    .line 22
    invoke-virtual {v0, p0, v2, v3}, Lsun/misc/Unsafe;->getIntVolatile(Ljava/lang/Object;J)I

    .line 23
    .line 24
    .line 25
    move-result p0

    .line 26
    const/4 v0, 0x1

    .line 27
    if-ne p0, v0, :cond_1

    .line 28
    .line 29
    const-string p0, "Completing"

    .line 30
    .line 31
    return-object p0

    .line 32
    :cond_1
    return-object v1

    .line 33
    :cond_2
    instance-of v0, p0, Ls5;

    .line 34
    .line 35
    if-eqz v0, :cond_4

    .line 36
    .line 37
    check-cast p0, Ls5;

    .line 38
    .line 39
    invoke-interface {p0}, Ls5;->a()Z

    .line 40
    .line 41
    .line 42
    move-result p0

    .line 43
    if-eqz p0, :cond_3

    .line 44
    .line 45
    return-object v1

    .line 46
    :cond_3
    const-string p0, "New"

    .line 47
    .line 48
    return-object p0

    .line 49
    :cond_4
    instance-of p0, p0, La1;

    .line 50
    .line 51
    if-eqz p0, :cond_5

    .line 52
    .line 53
    const-string p0, "Cancelled"

    .line 54
    .line 55
    return-object p0

    .line 56
    :cond_5
    const-string p0, "Completed"

    .line 57
    .line 58
    return-object p0
.end method

.method public static r(Ljava/lang/Throwable;Ljava/util/ArrayList;)V
    .registers 8

    .line 1
    invoke-interface {p1}, Ljava/util/List;->size()I

    .line 2
    .line 3
    .line 4
    move-result v0

    .line 5
    const/4 v1, 0x1

    .line 6
    if-le v0, v1, :cond_3

    .line 7
    .line 8
    invoke-interface {p1}, Ljava/util/List;->size()I

    .line 9
    .line 10
    .line 11
    move-result v0

    .line 12
    new-instance v1, Ljava/util/IdentityHashMap;

    .line 13
    .line 14
    invoke-direct {v1, v0}, Ljava/util/IdentityHashMap;-><init>(I)V

    .line 15
    .line 16
    .line 17
    invoke-static {v1}, Ljava/util/Collections;->newSetFromMap(Ljava/util/Map;)Ljava/util/Set;

    .line 18
    .line 19
    .line 20
    move-result-object v0

    .line 21
    sget-boolean v1, La3;->b:Z

    .line 22
    .line 23
    if-nez v1, :cond_0

    .line 24
    .line 25
    move-object v1, p0

    .line 26
    goto :goto_0

    .line 27
    :cond_0
    invoke-static {p0}, Lb8;->c(Ljava/lang/Throwable;)Ljava/lang/Throwable;

    .line 28
    .line 29
    .line 30
    move-result-object v1

    .line 31
    :goto_0
    invoke-virtual {p1}, Ljava/util/ArrayList;->size()I

    .line 32
    .line 33
    .line 34
    move-result v2

    .line 35
    const/4 v3, 0x0

    .line 36
    :cond_1
    :goto_1
    if-ge v3, v2, :cond_3

    .line 37
    .line 38
    invoke-virtual {p1, v3}, Ljava/util/ArrayList;->get(I)Ljava/lang/Object;

    .line 39
    .line 40
    .line 41
    move-result-object v4

    .line 42
    add-int/lit8 v3, v3, 0x1

    .line 43
    .line 44
    check-cast v4, Ljava/lang/Throwable;

    .line 45
    .line 46
    sget-boolean v5, La3;->b:Z

    .line 47
    .line 48
    if-eqz v5, :cond_2

    .line 49
    .line 50
    invoke-static {v4}, Lb8;->c(Ljava/lang/Throwable;)Ljava/lang/Throwable;

    .line 51
    .line 52
    .line 53
    move-result-object v4

    .line 54
    :cond_2
    if-eq v4, p0, :cond_1

    .line 55
    .line 56
    if-eq v4, v1, :cond_1

    .line 57
    .line 58
    instance-of v5, v4, Ljava/util/concurrent/CancellationException;

    .line 59
    .line 60
    if-nez v5, :cond_1

    .line 61
    .line 62
    invoke-interface {v0, v4}, Ljava/util/Set;->add(Ljava/lang/Object;)Z

    .line 63
    .line 64
    .line 65
    move-result v5

    .line 66
    if-eqz v5, :cond_1

    .line 67
    .line 68
    invoke-static {p0, v4}, Lc3;->a(Ljava/lang/Throwable;Ljava/lang/Throwable;)V

    .line 69
    .line 70
    .line 71
    goto :goto_1

    .line 72
    :cond_3
    return-void
.end method


# virtual methods
.method public final A(Li6;Ljava/util/ArrayList;)Ljava/lang/Throwable;
    .registers 7

    .line 1
    invoke-interface {p2}, Ljava/util/List;->isEmpty()Z

    .line 2
    .line 3
    .line 4
    move-result v0

    .line 5
    const/4 v1, 0x0

    .line 6
    if-eqz v0, :cond_1

    .line 7
    .line 8
    invoke-virtual {p1}, Li6;->e()Z

    .line 9
    .line 10
    .line 11
    move-result p1

    .line 12
    if-eqz p1, :cond_0

    .line 13
    .line 14
    new-instance p1, Ld6;

    .line 15
    .line 16
    invoke-virtual {p0}, Lj6;->w()Ljava/lang/String;

    .line 17
    .line 18
    .line 19
    move-result-object p2

    .line 20
    invoke-direct {p1, p2, v1, p0}, Ld6;-><init>(Ljava/lang/String;Ljava/lang/Throwable;Lc6;)V

    .line 21
    .line 22
    .line 23
    return-object p1

    .line 24
    :cond_0
    return-object v1

    .line 25
    :cond_1
    invoke-virtual {p2}, Ljava/util/ArrayList;->size()I

    .line 26
    .line 27
    .line 28
    move-result p0

    .line 29
    const/4 p1, 0x0

    .line 30
    move v0, p1

    .line 31
    :cond_2
    if-ge v0, p0, :cond_3

    .line 32
    .line 33
    invoke-virtual {p2, v0}, Ljava/util/ArrayList;->get(I)Ljava/lang/Object;

    .line 34
    .line 35
    .line 36
    move-result-object v2

    .line 37
    add-int/lit8 v0, v0, 0x1

    .line 38
    .line 39
    move-object v3, v2

    .line 40
    check-cast v3, Ljava/lang/Throwable;

    .line 41
    .line 42
    instance-of v3, v3, Ljava/util/concurrent/CancellationException;

    .line 43
    .line 44
    if-nez v3, :cond_2

    .line 45
    .line 46
    goto :goto_0

    .line 47
    :cond_3
    move-object v2, v1

    .line 48
    :goto_0
    check-cast v2, Ljava/lang/Throwable;

    .line 49
    .line 50
    if-eqz v2, :cond_4

    .line 51
    .line 52
    return-object v2

    .line 53
    :cond_4
    invoke-interface {p2, p1}, Ljava/util/List;->get(I)Ljava/lang/Object;

    .line 54
    .line 55
    .line 56
    move-result-object p0

    .line 57
    check-cast p0, Ljava/lang/Throwable;

    .line 58
    .line 59
    instance-of v0, p0, Lv8;

    .line 60
    .line 61
    if-eqz v0, :cond_7

    .line 62
    .line 63
    invoke-virtual {p2}, Ljava/util/ArrayList;->size()I

    .line 64
    .line 65
    .line 66
    move-result v0

    .line 67
    :cond_5
    if-ge p1, v0, :cond_6

    .line 68
    .line 69
    invoke-virtual {p2, p1}, Ljava/util/ArrayList;->get(I)Ljava/lang/Object;

    .line 70
    .line 71
    .line 72
    move-result-object v2

    .line 73
    add-int/lit8 p1, p1, 0x1

    .line 74
    .line 75
    move-object v3, v2

    .line 76
    check-cast v3, Ljava/lang/Throwable;

    .line 77
    .line 78
    if-eq v3, p0, :cond_5

    .line 79
    .line 80
    instance-of v3, v3, Lv8;

    .line 81
    .line 82
    if-eqz v3, :cond_5

    .line 83
    .line 84
    move-object v1, v2

    .line 85
    :cond_6
    check-cast v1, Ljava/lang/Throwable;

    .line 86
    .line 87
    if-eqz v1, :cond_7

    .line 88
    .line 89
    return-object v1

    .line 90
    :cond_7
    return-object p0
.end method

.method public final B(Ls5;)Lx6;
    .registers 4

    .line 1
    invoke-interface {p1}, Ls5;->d()Lx6;

    .line 2
    .line 3
    .line 4
    move-result-object v0

    .line 5
    if-nez v0, :cond_2

    .line 6
    .line 7
    instance-of v0, p1, Ls3;

    .line 8
    .line 9
    if-eqz v0, :cond_0

    .line 10
    .line 11
    new-instance p0, Lx6;

    .line 12
    .line 13
    invoke-direct {p0}, Lo6;-><init>()V

    .line 14
    .line 15
    .line 16
    return-object p0

    .line 17
    :cond_0
    instance-of v0, p1, Lf6;

    .line 18
    .line 19
    const/4 v1, 0x0

    .line 20
    if-eqz v0, :cond_1

    .line 21
    .line 22
    check-cast p1, Lf6;

    .line 23
    .line 24
    invoke-virtual {p0, p1}, Lj6;->O(Lf6;)V

    .line 25
    .line 26
    .line 27
    return-object v1

    .line 28
    :cond_1
    const-string p0, "State should have list: "

    .line 29
    .line 30
    invoke-static {p0, p1}, Lq;->d(Ljava/lang/String;Ljava/lang/Object;)V

    .line 31
    .line 32
    .line 33
    return-object v1

    .line 34
    :cond_2
    return-object v0
.end method

.method public final C()Ljava/lang/Object;
    .registers 4

    .line 1
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 2
    .line 3
    sget-wide v1, Lj6;->c:J

    .line 4
    .line 5
    invoke-virtual {v0, p0, v1, v2}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 6
    .line 7
    .line 8
    move-result-object p0

    .line 9
    return-object p0
.end method

.method public D(Ljava/lang/Throwable;)Z
    .registers 2

    .line 1
    const/4 p0, 0x0

    .line 2
    return p0
.end method

.method public abstract E(Lb1;)V
.end method

.method public final F(ZLf6;)Lo3;
    .registers 9

    .line 1
    iput-object p0, p2, Lf6;->e:Lj6;

    .line 2
    .line 3
    :goto_0
    invoke-virtual {p0}, Lj6;->C()Ljava/lang/Object;

    .line 4
    .line 5
    .line 6
    move-result-object v4

    .line 7
    instance-of v0, v4, Ls3;

    .line 8
    .line 9
    if-eqz v0, :cond_1

    .line 10
    .line 11
    move-object v0, v4

    .line 12
    check-cast v0, Ls3;

    .line 13
    .line 14
    iget-boolean v1, v0, Ls3;->b:Z

    .line 15
    .line 16
    if-eqz v1, :cond_0

    .line 17
    .line 18
    :goto_1
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 19
    .line 20
    sget-wide v2, Lj6;->c:J

    .line 21
    .line 22
    move-object v1, p0

    .line 23
    move-object v5, p2

    .line 24
    invoke-virtual/range {v0 .. v5}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 25
    .line 26
    .line 27
    move-result p0

    .line 28
    if-nez p0, :cond_7

    .line 29
    .line 30
    invoke-virtual {v0, v1, v2, v3}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 31
    .line 32
    .line 33
    move-result-object p0

    .line 34
    if-ne p0, v4, :cond_8

    .line 35
    .line 36
    move-object p0, v1

    .line 37
    move-object p2, v5

    .line 38
    goto :goto_1

    .line 39
    :cond_0
    move-object v1, p0

    .line 40
    move-object v5, p2

    .line 41
    invoke-virtual {v1, v0}, Lj6;->N(Ls3;)V

    .line 42
    .line 43
    .line 44
    goto :goto_4

    .line 45
    :cond_1
    move-object v1, p0

    .line 46
    move-object v5, p2

    .line 47
    instance-of p0, v4, Ls5;

    .line 48
    .line 49
    sget-object p2, Lz6;->b:Lz6;

    .line 50
    .line 51
    const/4 v0, 0x0

    .line 52
    if-eqz p0, :cond_9

    .line 53
    .line 54
    move-object p0, v4

    .line 55
    check-cast p0, Ls5;

    .line 56
    .line 57
    invoke-interface {p0}, Ls5;->d()Lx6;

    .line 58
    .line 59
    .line 60
    move-result-object v2

    .line 61
    if-nez v2, :cond_2

    .line 62
    .line 63
    check-cast v4, Lf6;

    .line 64
    .line 65
    invoke-virtual {v1, v4}, Lj6;->O(Lf6;)V

    .line 66
    .line 67
    .line 68
    goto :goto_4

    .line 69
    :cond_2
    invoke-virtual {v5}, Lf6;->m()Z

    .line 70
    .line 71
    .line 72
    move-result v3

    .line 73
    if-eqz v3, :cond_6

    .line 74
    .line 75
    instance-of v3, p0, Li6;

    .line 76
    .line 77
    if-eqz v3, :cond_3

    .line 78
    .line 79
    check-cast p0, Li6;

    .line 80
    .line 81
    goto :goto_2

    .line 82
    :cond_3
    move-object p0, v0

    .line 83
    :goto_2
    if-eqz p0, :cond_4

    .line 84
    .line 85
    invoke-virtual {p0}, Li6;->c()Ljava/lang/Throwable;

    .line 86
    .line 87
    .line 88
    move-result-object v0

    .line 89
    :cond_4
    if-nez v0, :cond_5

    .line 90
    .line 91
    const/4 p0, 0x5

    .line 92
    invoke-virtual {v2, v5, p0}, Lo6;->e(Lo6;I)Z

    .line 93
    .line 94
    .line 95
    move-result p0

    .line 96
    goto :goto_3

    .line 97
    :cond_5
    if-eqz p1, :cond_c

    .line 98
    .line 99
    invoke-virtual {v5, v0}, Lf6;->n(Ljava/lang/Throwable;)V

    .line 100
    .line 101
    .line 102
    return-object p2

    .line 103
    :cond_6
    const/4 p0, 0x1

    .line 104
    invoke-virtual {v2, v5, p0}, Lo6;->e(Lo6;I)Z

    .line 105
    .line 106
    .line 107
    move-result p0

    .line 108
    :goto_3
    if-eqz p0, :cond_8

    .line 109
    .line 110
    :cond_7
    return-object v5

    .line 111
    :cond_8
    :goto_4
    move-object p0, v1

    .line 112
    move-object p2, v5

    .line 113
    goto :goto_0

    .line 114
    :cond_9
    if-eqz p1, :cond_c

    .line 115
    .line 116
    invoke-virtual {v1}, Lj6;->C()Ljava/lang/Object;

    .line 117
    .line 118
    .line 119
    move-result-object p0

    .line 120
    instance-of p1, p0, La1;

    .line 121
    .line 122
    if-eqz p1, :cond_a

    .line 123
    .line 124
    check-cast p0, La1;

    .line 125
    .line 126
    goto :goto_5

    .line 127
    :cond_a
    move-object p0, v0

    .line 128
    :goto_5
    if-eqz p0, :cond_b

    .line 129
    .line 130
    iget-object v0, p0, La1;->a:Ljava/lang/Throwable;

    .line 131
    .line 132
    :cond_b
    invoke-virtual {v5, v0}, Lf6;->n(Ljava/lang/Throwable;)V

    .line 133
    .line 134
    .line 135
    :cond_c
    return-object p2
.end method

.method public G()Z
    .registers 1

    .line 1
    instance-of p0, p0, Ln;

    .line 2
    .line 3
    return p0
.end method

.method public final H(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 5

    .line 1
    :cond_0
    invoke-virtual {p0}, Lj6;->C()Ljava/lang/Object;

    .line 2
    .line 3
    .line 4
    move-result-object v0

    .line 5
    invoke-virtual {p0, v0, p1}, Lj6;->R(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;

    .line 6
    .line 7
    .line 8
    move-result-object v0

    .line 9
    sget-object v1, Ly8;->b:Lp2;

    .line 10
    .line 11
    if-ne v0, v1, :cond_3

    .line 12
    .line 13
    new-instance v0, Ljava/lang/IllegalStateException;

    .line 14
    .line 15
    new-instance v1, Ljava/lang/StringBuilder;

    .line 16
    .line 17
    const-string v2, "Job "

    .line 18
    .line 19
    invoke-direct {v1, v2}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 20
    .line 21
    .line 22
    invoke-virtual {v1, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 23
    .line 24
    .line 25
    const-string p0, " is already complete or completing, but is being completed with "

    .line 26
    .line 27
    invoke-virtual {v1, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 28
    .line 29
    .line 30
    invoke-virtual {v1, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 31
    .line 32
    .line 33
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 34
    .line 35
    .line 36
    move-result-object p0

    .line 37
    instance-of v1, p1, La1;

    .line 38
    .line 39
    const/4 v2, 0x0

    .line 40
    if-eqz v1, :cond_1

    .line 41
    .line 42
    check-cast p1, La1;

    .line 43
    .line 44
    goto :goto_0

    .line 45
    :cond_1
    move-object p1, v2

    .line 46
    :goto_0
    if-eqz p1, :cond_2

    .line 47
    .line 48
    iget-object v2, p1, La1;->a:Ljava/lang/Throwable;

    .line 49
    .line 50
    :cond_2
    invoke-direct {v0, p0, v2}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;Ljava/lang/Throwable;)V

    .line 51
    .line 52
    .line 53
    throw v0

    .line 54
    :cond_3
    sget-object v1, Ly8;->d:Lp2;

    .line 55
    .line 56
    if-eq v0, v1, :cond_0

    .line 57
    .line 58
    return-object v0
.end method

.method public I()Ljava/lang/String;
    .registers 1

    .line 1
    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 2
    .line 3
    .line 4
    move-result-object p0

    .line 5
    invoke-virtual {p0}, Ljava/lang/Class;->getSimpleName()Ljava/lang/String;

    .line 6
    .line 7
    .line 8
    move-result-object p0

    .line 9
    return-object p0
.end method

.method public final K(Lx6;Ljava/lang/Throwable;)V
    .registers 8

    .line 1
    new-instance v0, Lm6;

    .line 2
    .line 3
    const/4 v1, 0x4

    .line 4
    invoke-direct {v0, v1}, Lm6;-><init>(I)V

    .line 5
    .line 6
    .line 7
    invoke-virtual {p1, v0, v1}, Lo6;->e(Lo6;I)Z

    .line 8
    .line 9
    .line 10
    invoke-virtual {p1}, Lo6;->h()Ljava/lang/Object;

    .line 11
    .line 12
    .line 13
    move-result-object v0

    .line 14
    invoke-virtual {v0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 15
    .line 16
    .line 17
    check-cast v0, Lo6;

    .line 18
    .line 19
    const/4 v1, 0x0

    .line 20
    :goto_0
    invoke-virtual {v0, p1}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z

    .line 21
    .line 22
    .line 23
    move-result v2

    .line 24
    if-nez v2, :cond_2

    .line 25
    .line 26
    instance-of v2, v0, Lf6;

    .line 27
    .line 28
    if-eqz v2, :cond_1

    .line 29
    .line 30
    move-object v2, v0

    .line 31
    check-cast v2, Lf6;

    .line 32
    .line 33
    invoke-virtual {v2}, Lf6;->m()Z

    .line 34
    .line 35
    .line 36
    move-result v2

    .line 37
    if-eqz v2, :cond_1

    .line 38
    .line 39
    :try_start_0
    move-object v2, v0

    .line 40
    check-cast v2, Lf6;

    .line 41
    .line 42
    invoke-virtual {v2, p2}, Lf6;->n(Ljava/lang/Throwable;)V
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 43
    .line 44
    .line 45
    goto :goto_1

    .line 46
    :catchall_0
    move-exception v2

    .line 47
    if-eqz v1, :cond_0

    .line 48
    .line 49
    invoke-static {v1, v2}, Lc3;->a(Ljava/lang/Throwable;Ljava/lang/Throwable;)V

    .line 50
    .line 51
    .line 52
    goto :goto_1

    .line 53
    :cond_0
    new-instance v1, Lb1;

    .line 54
    .line 55
    new-instance v3, Ljava/lang/StringBuilder;

    .line 56
    .line 57
    const-string v4, "Exception in completion handler "

    .line 58
    .line 59
    invoke-direct {v3, v4}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 60
    .line 61
    .line 62
    invoke-virtual {v3, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 63
    .line 64
    .line 65
    const-string v4, " for "

    .line 66
    .line 67
    invoke-virtual {v3, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 68
    .line 69
    .line 70
    invoke-virtual {v3, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 71
    .line 72
    .line 73
    invoke-virtual {v3}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 74
    .line 75
    .line 76
    move-result-object v3

    .line 77
    invoke-direct {v1, v3, v2}, Ljava/lang/RuntimeException;-><init>(Ljava/lang/String;Ljava/lang/Throwable;)V

    .line 78
    .line 79
    .line 80
    :cond_1
    :goto_1
    invoke-virtual {v0}, Lo6;->i()Lo6;

    .line 81
    .line 82
    .line 83
    move-result-object v0

    .line 84
    goto :goto_0

    .line 85
    :cond_2
    if-eqz v1, :cond_3

    .line 86
    .line 87
    invoke-virtual {p0, v1}, Lj6;->E(Lb1;)V

    .line 88
    .line 89
    .line 90
    :cond_3
    invoke-virtual {p0, p2}, Lj6;->v(Ljava/lang/Throwable;)Z

    .line 91
    .line 92
    .line 93
    return-void
.end method

.method public abstract L(Ljava/lang/Object;)V
.end method

.method public final M()V
    .registers 1

    .line 1
    return-void
.end method

.method public final N(Ls3;)V
    .registers 10

    .line 1
    new-instance v0, Lx6;

    .line 2
    .line 3
    invoke-direct {v0}, Lo6;-><init>()V

    .line 4
    .line 5
    .line 6
    iget-boolean v1, p1, Ls3;->b:Z

    .line 7
    .line 8
    if-eqz v1, :cond_0

    .line 9
    .line 10
    move-object v7, v0

    .line 11
    goto :goto_0

    .line 12
    :cond_0
    new-instance v1, Lr5;

    .line 13
    .line 14
    invoke-direct {v1, v0}, Lr5;-><init>(Lx6;)V

    .line 15
    .line 16
    .line 17
    move-object v7, v1

    .line 18
    :goto_0
    sget-object v2, Li;->a:Lsun/misc/Unsafe;

    .line 19
    .line 20
    sget-wide v4, Lj6;->c:J

    .line 21
    .line 22
    move-object v3, p0

    .line 23
    move-object v6, p1

    .line 24
    invoke-virtual/range {v2 .. v7}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 25
    .line 26
    .line 27
    move-result p0

    .line 28
    if-nez p0, :cond_1

    .line 29
    .line 30
    invoke-virtual {v2, v3, v4, v5}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 31
    .line 32
    .line 33
    move-result-object p0

    .line 34
    if-eq p0, v6, :cond_2

    .line 35
    .line 36
    :cond_1
    return-void

    .line 37
    :cond_2
    move-object p0, v3

    .line 38
    move-object p1, v6

    .line 39
    goto :goto_0
.end method

.method public final O(Lf6;)V
    .registers 16

    .line 1
    new-instance v5, Lx6;

    .line 2
    .line 3
    invoke-direct {v5}, Lo6;-><init>()V

    .line 4
    .line 5
    .line 6
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 7
    .line 8
    sget-wide v1, Lo6;->c:J

    .line 9
    .line 10
    invoke-virtual {v0, v5, v1, v2, p1}, Lsun/misc/Unsafe;->putObjectVolatile(Ljava/lang/Object;JLjava/lang/Object;)V

    .line 11
    .line 12
    .line 13
    sget-wide v6, Lo6;->b:J

    .line 14
    .line 15
    invoke-virtual {v0, v5, v6, v7, p1}, Lsun/misc/Unsafe;->putObjectVolatile(Ljava/lang/Object;JLjava/lang/Object;)V

    .line 16
    .line 17
    .line 18
    :goto_0
    invoke-virtual {p1}, Lo6;->h()Ljava/lang/Object;

    .line 19
    .line 20
    .line 21
    move-result-object v0

    .line 22
    if-eq v0, p1, :cond_0

    .line 23
    .line 24
    move-object v1, p1

    .line 25
    goto :goto_2

    .line 26
    :cond_0
    :goto_1
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 27
    .line 28
    sget-wide v2, Lo6;->b:J

    .line 29
    .line 30
    move-object v4, p1

    .line 31
    move-object v1, p1

    .line 32
    invoke-virtual/range {v0 .. v5}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 33
    .line 34
    .line 35
    move-result p1

    .line 36
    if-eqz p1, :cond_3

    .line 37
    .line 38
    invoke-virtual {v5, v1}, Lo6;->g(Lo6;)V

    .line 39
    .line 40
    .line 41
    :goto_2
    invoke-virtual {v1}, Lo6;->i()Lo6;

    .line 42
    .line 43
    .line 44
    move-result-object v13

    .line 45
    :goto_3
    sget-object v8, Li;->a:Lsun/misc/Unsafe;

    .line 46
    .line 47
    sget-wide v10, Lj6;->c:J

    .line 48
    .line 49
    move-object v9, p0

    .line 50
    move-object v12, v1

    .line 51
    invoke-virtual/range {v8 .. v13}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 52
    .line 53
    .line 54
    move-result p0

    .line 55
    if-nez p0, :cond_1

    .line 56
    .line 57
    invoke-virtual {v8, v9, v10, v11}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 58
    .line 59
    .line 60
    move-result-object p0

    .line 61
    if-eq p0, v1, :cond_2

    .line 62
    .line 63
    :cond_1
    return-void

    .line 64
    :cond_2
    move-object p0, v9

    .line 65
    goto :goto_3

    .line 66
    :cond_3
    move-object v9, p0

    .line 67
    invoke-virtual {v0, v1, v6, v7}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 68
    .line 69
    .line 70
    move-result-object p0

    .line 71
    move-object p1, v1

    .line 72
    if-eq p0, v1, :cond_4

    .line 73
    .line 74
    move-object p0, v9

    .line 75
    goto :goto_0

    .line 76
    :cond_4
    move-object p0, v9

    .line 77
    goto :goto_1
.end method

.method public final P(Ljava/lang/Object;)I
    .registers 11

    .line 1
    instance-of v0, p1, Ls3;

    .line 2
    .line 3
    sget-wide v6, Lj6;->c:J

    .line 4
    .line 5
    const/4 v8, 0x1

    .line 6
    if-eqz v0, :cond_2

    .line 7
    .line 8
    move-object v0, p1

    .line 9
    check-cast v0, Ls3;

    .line 10
    .line 11
    iget-boolean v0, v0, Ls3;->b:Z

    .line 12
    .line 13
    if-nez v0, :cond_5

    .line 14
    .line 15
    sget-object v5, Ly8;->h:Ls3;

    .line 16
    .line 17
    :cond_0
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 18
    .line 19
    sget-wide v2, Lj6;->c:J

    .line 20
    .line 21
    move-object v1, p0

    .line 22
    move-object v4, p1

    .line 23
    invoke-virtual/range {v0 .. v5}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 24
    .line 25
    .line 26
    move-result v2

    .line 27
    if-eqz v2, :cond_1

    .line 28
    .line 29
    return v8

    .line 30
    :cond_1
    invoke-virtual {v0, p0, v6, v7}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 31
    .line 32
    .line 33
    move-result-object v0

    .line 34
    if-eq v0, p1, :cond_0

    .line 35
    .line 36
    goto :goto_0

    .line 37
    :cond_2
    instance-of v0, p1, Lr5;

    .line 38
    .line 39
    if-eqz v0, :cond_5

    .line 40
    .line 41
    move-object v0, p1

    .line 42
    check-cast v0, Lr5;

    .line 43
    .line 44
    iget-object v5, v0, Lr5;->b:Lx6;

    .line 45
    .line 46
    :cond_3
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 47
    .line 48
    sget-wide v2, Lj6;->c:J

    .line 49
    .line 50
    move-object v1, p0

    .line 51
    move-object v4, p1

    .line 52
    invoke-virtual/range {v0 .. v5}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 53
    .line 54
    .line 55
    move-result v2

    .line 56
    if-eqz v2, :cond_4

    .line 57
    .line 58
    return v8

    .line 59
    :cond_4
    invoke-virtual {v0, p0, v6, v7}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 60
    .line 61
    .line 62
    move-result-object v0

    .line 63
    if-eq v0, p1, :cond_3

    .line 64
    .line 65
    :goto_0
    const/4 v0, -0x1

    .line 66
    return v0

    .line 67
    :cond_5
    const/4 v0, 0x0

    .line 68
    return v0
.end method

.method public final R(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 16

    .line 1
    instance-of v0, p1, Ls5;

    .line 2
    .line 3
    if-nez v0, :cond_0

    .line 4
    .line 5
    sget-object p0, Ly8;->b:Lp2;

    .line 6
    .line 7
    return-object p0

    .line 8
    :cond_0
    instance-of v0, p1, Ls3;

    .line 9
    .line 10
    if-nez v0, :cond_1

    .line 11
    .line 12
    instance-of v0, p1, Lf6;

    .line 13
    .line 14
    if-eqz v0, :cond_5

    .line 15
    .line 16
    :cond_1
    instance-of v0, p1, Li0;

    .line 17
    .line 18
    if-nez v0, :cond_5

    .line 19
    .line 20
    instance-of v0, p2, La1;

    .line 21
    .line 22
    if-nez v0, :cond_5

    .line 23
    .line 24
    move-object v5, p1

    .line 25
    check-cast v5, Ls5;

    .line 26
    .line 27
    sget-boolean p1, La3;->a:Z

    .line 28
    .line 29
    instance-of p1, p2, Ls5;

    .line 30
    .line 31
    if-eqz p1, :cond_2

    .line 32
    .line 33
    new-instance p1, Lt5;

    .line 34
    .line 35
    move-object v0, p2

    .line 36
    check-cast v0, Ls5;

    .line 37
    .line 38
    invoke-direct {p1, v0}, Lt5;-><init>(Ls5;)V

    .line 39
    .line 40
    .line 41
    move-object v6, p1

    .line 42
    goto :goto_0

    .line 43
    :cond_2
    move-object v6, p2

    .line 44
    :goto_0
    sget-object v1, Li;->a:Lsun/misc/Unsafe;

    .line 45
    .line 46
    sget-wide v3, Lj6;->c:J

    .line 47
    .line 48
    move-object v2, p0

    .line 49
    invoke-virtual/range {v1 .. v6}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 50
    .line 51
    .line 52
    move-result p0

    .line 53
    if-eqz p0, :cond_3

    .line 54
    .line 55
    invoke-virtual {v2, p2}, Lj6;->L(Ljava/lang/Object;)V

    .line 56
    .line 57
    .line 58
    invoke-virtual {v2, v5, p2}, Lj6;->x(Ls5;Ljava/lang/Object;)V

    .line 59
    .line 60
    .line 61
    return-object p2

    .line 62
    :cond_3
    invoke-virtual {v1, v2, v3, v4}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 63
    .line 64
    .line 65
    move-result-object p0

    .line 66
    if-eq p0, v5, :cond_4

    .line 67
    .line 68
    sget-object p0, Ly8;->d:Lp2;

    .line 69
    .line 70
    return-object p0

    .line 71
    :cond_4
    move-object p0, v2

    .line 72
    goto :goto_0

    .line 73
    :cond_5
    move-object v2, p0

    .line 74
    move-object v11, p1

    .line 75
    check-cast v11, Ls5;

    .line 76
    .line 77
    invoke-virtual {v2, v11}, Lj6;->B(Ls5;)Lx6;

    .line 78
    .line 79
    .line 80
    move-result-object p0

    .line 81
    if-nez p0, :cond_6

    .line 82
    .line 83
    sget-object p0, Ly8;->d:Lp2;

    .line 84
    .line 85
    return-object p0

    .line 86
    :cond_6
    instance-of p1, v11, Li6;

    .line 87
    .line 88
    const/4 v0, 0x0

    .line 89
    if-eqz p1, :cond_7

    .line 90
    .line 91
    move-object p1, v11

    .line 92
    check-cast p1, Li6;

    .line 93
    .line 94
    goto :goto_1

    .line 95
    :cond_7
    move-object p1, v0

    .line 96
    :goto_1
    if-nez p1, :cond_8

    .line 97
    .line 98
    new-instance p1, Li6;

    .line 99
    .line 100
    invoke-direct {p1, p0, v0}, Li6;-><init>(Lx6;Ljava/lang/Throwable;)V

    .line 101
    .line 102
    .line 103
    :cond_8
    move-object v12, p1

    .line 104
    monitor-enter v12

    .line 105
    :try_start_0
    sget-object p1, Li;->a:Lsun/misc/Unsafe;

    .line 106
    .line 107
    sget-wide v3, Li6;->d:J

    .line 108
    .line 109
    invoke-virtual {p1, v12, v3, v4}, Lsun/misc/Unsafe;->getIntVolatile(Ljava/lang/Object;J)I

    .line 110
    .line 111
    .line 112
    move-result v1

    .line 113
    const/4 v5, 0x1

    .line 114
    if-ne v1, v5, :cond_9

    .line 115
    .line 116
    move v1, v5

    .line 117
    goto :goto_2

    .line 118
    :cond_9
    const/4 v1, 0x0

    .line 119
    :goto_2
    if-eqz v1, :cond_a

    .line 120
    .line 121
    sget-object p0, Ly8;->b:Lp2;
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 122
    .line 123
    monitor-exit v12

    .line 124
    return-object p0

    .line 125
    :cond_a
    :try_start_1
    invoke-virtual {p1, v12, v3, v4, v5}, Lsun/misc/Unsafe;->putIntVolatile(Ljava/lang/Object;JI)V

    .line 126
    .line 127
    .line 128
    if-eq v12, v11, :cond_c

    .line 129
    .line 130
    :cond_b
    sget-object v7, Li;->a:Lsun/misc/Unsafe;

    .line 131
    .line 132
    sget-wide v9, Lj6;->c:J

    .line 133
    .line 134
    move-object v8, v2

    .line 135
    invoke-virtual/range {v7 .. v12}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 136
    .line 137
    .line 138
    move-result p1

    .line 139
    move-object v2, v8

    .line 140
    if-nez p1, :cond_c

    .line 141
    .line 142
    invoke-virtual {v7, v2, v9, v10}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 143
    .line 144
    .line 145
    move-result-object p1

    .line 146
    if-eq p1, v11, :cond_b

    .line 147
    .line 148
    sget-object p0, Ly8;->d:Lp2;
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_0

    .line 149
    .line 150
    monitor-exit v12

    .line 151
    return-object p0

    .line 152
    :cond_c
    :try_start_2
    sget-boolean p1, La3;->a:Z

    .line 153
    .line 154
    invoke-virtual {v12}, Li6;->e()Z

    .line 155
    .line 156
    .line 157
    move-result p1

    .line 158
    instance-of v1, p2, La1;

    .line 159
    .line 160
    if-eqz v1, :cond_d

    .line 161
    .line 162
    move-object v1, p2

    .line 163
    check-cast v1, La1;

    .line 164
    .line 165
    goto :goto_3

    .line 166
    :cond_d
    move-object v1, v0

    .line 167
    :goto_3
    if-eqz v1, :cond_e

    .line 168
    .line 169
    iget-object v1, v1, La1;->a:Ljava/lang/Throwable;

    .line 170
    .line 171
    invoke-virtual {v12, v1}, Li6;->b(Ljava/lang/Throwable;)V

    .line 172
    .line 173
    .line 174
    :cond_e
    invoke-virtual {v12}, Li6;->c()Ljava/lang/Throwable;

    .line 175
    .line 176
    .line 177
    move-result-object v1
    :try_end_2
    .catchall {:try_start_2 .. :try_end_2} :catchall_0

    .line 178
    if-nez p1, :cond_f

    .line 179
    .line 180
    move-object v0, v1

    .line 181
    :cond_f
    monitor-exit v12

    .line 182
    if-eqz v0, :cond_10

    .line 183
    .line 184
    invoke-virtual {v2, p0, v0}, Lj6;->K(Lx6;Ljava/lang/Throwable;)V

    .line 185
    .line 186
    .line 187
    :cond_10
    invoke-static {p0}, Lj6;->J(Lo6;)Li0;

    .line 188
    .line 189
    .line 190
    move-result-object p1

    .line 191
    if-eqz p1, :cond_11

    .line 192
    .line 193
    invoke-virtual {v2, v12, p1, p2}, Lj6;->S(Li6;Li0;Ljava/lang/Object;)Z

    .line 194
    .line 195
    .line 196
    move-result p1

    .line 197
    if-eqz p1, :cond_11

    .line 198
    .line 199
    sget-object p0, Ly8;->c:Lp2;

    .line 200
    .line 201
    return-object p0

    .line 202
    :cond_11
    new-instance p1, Lm6;

    .line 203
    .line 204
    const/4 v0, 0x2

    .line 205
    invoke-direct {p1, v0}, Lm6;-><init>(I)V

    .line 206
    .line 207
    .line 208
    invoke-virtual {p0, p1, v0}, Lo6;->e(Lo6;I)Z

    .line 209
    .line 210
    .line 211
    invoke-static {p0}, Lj6;->J(Lo6;)Li0;

    .line 212
    .line 213
    .line 214
    move-result-object p0

    .line 215
    if-eqz p0, :cond_12

    .line 216
    .line 217
    invoke-virtual {v2, v12, p0, p2}, Lj6;->S(Li6;Li0;Ljava/lang/Object;)Z

    .line 218
    .line 219
    .line 220
    move-result p0

    .line 221
    if-eqz p0, :cond_12

    .line 222
    .line 223
    sget-object p0, Ly8;->c:Lp2;

    .line 224
    .line 225
    return-object p0

    .line 226
    :cond_12
    invoke-virtual {v2, v12, p2}, Lj6;->z(Li6;Ljava/lang/Object;)Ljava/lang/Object;

    .line 227
    .line 228
    .line 229
    move-result-object p0

    .line 230
    return-object p0

    .line 231
    :catchall_0
    move-exception v0

    .line 232
    move-object p0, v0

    .line 233
    monitor-exit v12

    .line 234
    throw p0
.end method

.method public final S(Li6;Li0;Ljava/lang/Object;)Z
    .registers 7

    .line 1
    :cond_0
    iget-object v0, p2, Li0;->f:Lc;

    .line 2
    .line 3
    new-instance v1, Lh6;

    .line 4
    .line 5
    invoke-direct {v1, p0, p1, p2, p3}, Lh6;-><init>(Lj6;Li6;Li0;Ljava/lang/Object;)V

    .line 6
    .line 7
    .line 8
    const/4 v2, 0x0

    .line 9
    invoke-static {v0, v2, v1}, Ly7;->g(Lc6;ZLf6;)Lo3;

    .line 10
    .line 11
    .line 12
    move-result-object v0

    .line 13
    sget-object v1, Lz6;->b:Lz6;

    .line 14
    .line 15
    if-eq v0, v1, :cond_1

    .line 16
    .line 17
    const/4 p0, 0x1

    .line 18
    return p0

    .line 19
    :cond_1
    invoke-static {p2}, Lj6;->J(Lo6;)Li0;

    .line 20
    .line 21
    .line 22
    move-result-object p2

    .line 23
    if-nez p2, :cond_0

    .line 24
    .line 25
    return v2
.end method

.method public final a()Z
    .registers 2

    .line 1
    invoke-virtual {p0}, Lj6;->C()Ljava/lang/Object;

    .line 2
    .line 3
    .line 4
    move-result-object p0

    .line 5
    instance-of v0, p0, Ls5;

    .line 6
    .line 7
    if-eqz v0, :cond_0

    .line 8
    .line 9
    check-cast p0, Ls5;

    .line 10
    .line 11
    invoke-interface {p0}, Ls5;->a()Z

    .line 12
    .line 13
    .line 14
    move-result p0

    .line 15
    if-eqz p0, :cond_0

    .line 16
    .line 17
    const/4 p0, 0x1

    .line 18
    return p0

    .line 19
    :cond_0
    const/4 p0, 0x0

    .line 20
    return p0
.end method

.method public final b(Lk1;)Lj1;
    .registers 3

    .line 1
    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 2
    .line 3
    .line 4
    sget-object v0, Lh1;->d:Lh1;

    .line 5
    .line 6
    invoke-static {v0, p1}, Lw5;->a(Ljava/lang/Object;Ljava/lang/Object;)Z

    .line 7
    .line 8
    .line 9
    move-result p1

    .line 10
    if-eqz p1, :cond_0

    .line 11
    .line 12
    return-object p0

    .line 13
    :cond_0
    const/4 p0, 0x0

    .line 14
    return-object p0
.end method

.method public final c(ZZLe6;)Lo3;
    .registers 4

    .line 1
    if-eqz p1, :cond_0

    .line 2
    .line 3
    new-instance p1, Lz5;

    .line 4
    .line 5
    invoke-direct {p1, p3}, Lz5;-><init>(Le6;)V

    .line 6
    .line 7
    .line 8
    goto :goto_0

    .line 9
    :cond_0
    new-instance p1, La6;

    .line 10
    .line 11
    invoke-direct {p1, p3}, La6;-><init>(Le6;)V

    .line 12
    .line 13
    .line 14
    :goto_0
    invoke-virtual {p0, p2, p1}, Lj6;->F(ZLf6;)Lo3;

    .line 15
    .line 16
    .line 17
    move-result-object p0

    .line 18
    return-object p0
.end method

.method public final d()Ljava/util/concurrent/CancellationException;
    .registers 5

    .line 1
    invoke-virtual {p0}, Lj6;->C()Ljava/lang/Object;

    .line 2
    .line 3
    .line 4
    move-result-object v0

    .line 5
    instance-of v1, v0, Li6;

    .line 6
    .line 7
    const-string v2, "Job is still new or active: "

    .line 8
    .line 9
    const/4 v3, 0x0

    .line 10
    if-eqz v1, :cond_3

    .line 11
    .line 12
    check-cast v0, Li6;

    .line 13
    .line 14
    invoke-virtual {v0}, Li6;->c()Ljava/lang/Throwable;

    .line 15
    .line 16
    .line 17
    move-result-object v0

    .line 18
    if-eqz v0, :cond_2

    .line 19
    .line 20
    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 21
    .line 22
    .line 23
    move-result-object v1

    .line 24
    invoke-virtual {v1}, Ljava/lang/Class;->getSimpleName()Ljava/lang/String;

    .line 25
    .line 26
    .line 27
    move-result-object v1

    .line 28
    const-string v2, " is cancelling"

    .line 29
    .line 30
    invoke-virtual {v1, v2}, Ljava/lang/String;->concat(Ljava/lang/String;)Ljava/lang/String;

    .line 31
    .line 32
    .line 33
    move-result-object v1

    .line 34
    instance-of v2, v0, Ljava/util/concurrent/CancellationException;

    .line 35
    .line 36
    if-eqz v2, :cond_0

    .line 37
    .line 38
    move-object v3, v0

    .line 39
    check-cast v3, Ljava/util/concurrent/CancellationException;

    .line 40
    .line 41
    :cond_0
    if-nez v3, :cond_1

    .line 42
    .line 43
    new-instance v2, Ld6;

    .line 44
    .line 45
    invoke-direct {v2, v1, v0, p0}, Ld6;-><init>(Ljava/lang/String;Ljava/lang/Throwable;Lc6;)V

    .line 46
    .line 47
    .line 48
    return-object v2

    .line 49
    :cond_1
    return-object v3

    .line 50
    :cond_2
    invoke-static {v2, p0}, Lq;->d(Ljava/lang/String;Ljava/lang/Object;)V

    .line 51
    .line 52
    .line 53
    return-object v3

    .line 54
    :cond_3
    instance-of v1, v0, Ls5;

    .line 55
    .line 56
    if-nez v1, :cond_7

    .line 57
    .line 58
    instance-of v1, v0, La1;

    .line 59
    .line 60
    if-eqz v1, :cond_6

    .line 61
    .line 62
    check-cast v0, La1;

    .line 63
    .line 64
    iget-object v0, v0, La1;->a:Ljava/lang/Throwable;

    .line 65
    .line 66
    instance-of v1, v0, Ljava/util/concurrent/CancellationException;

    .line 67
    .line 68
    if-eqz v1, :cond_4

    .line 69
    .line 70
    move-object v3, v0

    .line 71
    check-cast v3, Ljava/util/concurrent/CancellationException;

    .line 72
    .line 73
    :cond_4
    if-nez v3, :cond_5

    .line 74
    .line 75
    new-instance v1, Ld6;

    .line 76
    .line 77
    invoke-virtual {p0}, Lj6;->w()Ljava/lang/String;

    .line 78
    .line 79
    .line 80
    move-result-object v2

    .line 81
    invoke-direct {v1, v2, v0, p0}, Ld6;-><init>(Ljava/lang/String;Ljava/lang/Throwable;Lc6;)V

    .line 82
    .line 83
    .line 84
    return-object v1

    .line 85
    :cond_5
    return-object v3

    .line 86
    :cond_6
    new-instance v0, Ld6;

    .line 87
    .line 88
    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 89
    .line 90
    .line 91
    move-result-object v1

    .line 92
    invoke-virtual {v1}, Ljava/lang/Class;->getSimpleName()Ljava/lang/String;

    .line 93
    .line 94
    .line 95
    move-result-object v1

    .line 96
    const-string v2, " has completed normally"

    .line 97
    .line 98
    invoke-virtual {v1, v2}, Ljava/lang/String;->concat(Ljava/lang/String;)Ljava/lang/String;

    .line 99
    .line 100
    .line 101
    move-result-object v1

    .line 102
    invoke-direct {v0, v1, v3, p0}, Ld6;-><init>(Ljava/lang/String;Ljava/lang/Throwable;Lc6;)V

    .line 103
    .line 104
    .line 105
    return-object v0

    .line 106
    :cond_7
    invoke-static {v2, p0}, Lq;->d(Ljava/lang/String;Ljava/lang/Object;)V

    .line 107
    .line 108
    .line 109
    return-object v3
.end method

.method public final e(Ln8;)Ljava/lang/Object;
    .registers 5

    .line 1
    :cond_0
    invoke-virtual {p0}, Lj6;->C()Ljava/lang/Object;

    .line 2
    .line 3
    .line 4
    move-result-object v0

    .line 5
    instance-of v1, v0, Ls5;

    .line 6
    .line 7
    sget-object v2, Lc9;->a:Lc9;

    .line 8
    .line 9
    if-nez v1, :cond_1

    .line 10
    .line 11
    iget-object p0, p1, Lg1;->c:Ll1;

    .line 12
    .line 13
    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 14
    .line 15
    .line 16
    invoke-static {p0}, Ly7;->d(Ll1;)V

    .line 17
    .line 18
    .line 19
    return-object v2

    .line 20
    :cond_1
    invoke-virtual {p0, v0}, Lj6;->P(Ljava/lang/Object;)I

    .line 21
    .line 22
    .line 23
    move-result v0

    .line 24
    if-ltz v0, :cond_0

    .line 25
    .line 26
    new-instance v0, Lz;

    .line 27
    .line 28
    invoke-static {p1}, Ly8;->g(Lf1;)Lf1;

    .line 29
    .line 30
    .line 31
    move-result-object p1

    .line 32
    const/4 v1, 0x1

    .line 33
    invoke-direct {v0, v1, p1}, Lz;-><init>(ILf1;)V

    .line 34
    .line 35
    .line 36
    invoke-virtual {v0}, Lz;->t()V

    .line 37
    .line 38
    .line 39
    new-instance p1, Lo7;

    .line 40
    .line 41
    invoke-direct {p1, v0}, Lo7;-><init>(Lz;)V

    .line 42
    .line 43
    .line 44
    invoke-static {p0, v1, p1}, Ly7;->g(Lc6;ZLf6;)Lo3;

    .line 45
    .line 46
    .line 47
    move-result-object p0

    .line 48
    new-instance p1, Lp3;

    .line 49
    .line 50
    invoke-direct {p1, p0}, Lp3;-><init>(Lo3;)V

    .line 51
    .line 52
    .line 53
    invoke-virtual {v0, p1}, Lz;->v(La7;)V

    .line 54
    .line 55
    .line 56
    invoke-virtual {v0}, Lz;->s()Ljava/lang/Object;

    .line 57
    .line 58
    .line 59
    move-result-object p0

    .line 60
    sget-object p1, Lx1;->b:Lx1;

    .line 61
    .line 62
    if-eq p0, p1, :cond_2

    .line 63
    .line 64
    move-object p0, v2

    .line 65
    :cond_2
    if-ne p0, p1, :cond_3

    .line 66
    .line 67
    return-object p0

    .line 68
    :cond_3
    return-object v2
.end method

.method public final getKey()Lk1;
    .registers 1

    .line 1
    sget-object p0, Lh1;->d:Lh1;

    .line 2
    .line 3
    return-object p0
.end method

.method public final k(Lk1;)Ll1;
    .registers 3

    .line 1
    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 2
    .line 3
    .line 4
    sget-object v0, Lh1;->d:Lh1;

    .line 5
    .line 6
    invoke-static {v0, p1}, Lw5;->a(Ljava/lang/Object;Ljava/lang/Object;)Z

    .line 7
    .line 8
    .line 9
    move-result p1

    .line 10
    if-eqz p1, :cond_0

    .line 11
    .line 12
    sget-object p0, Lt3;->b:Lt3;

    .line 13
    .line 14
    :cond_0
    return-object p0
.end method

.method public final l(Ljava/lang/Object;Lg5;)Ljava/lang/Object;
    .registers 3

    .line 1
    invoke-interface {p2, p1, p0}, Lg5;->c(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;

    .line 2
    .line 3
    .line 4
    move-result-object p0

    .line 5
    return-object p0
.end method

.method public final m(Lc;)Lh0;
    .registers 8

    .line 1
    new-instance v5, Li0;

    .line 2
    .line 3
    invoke-direct {v5, p1}, Li0;-><init>(Lc;)V

    .line 4
    .line 5
    .line 6
    iput-object p0, v5, Lf6;->e:Lj6;

    .line 7
    .line 8
    :goto_0
    invoke-virtual {p0}, Lj6;->C()Ljava/lang/Object;

    .line 9
    .line 10
    .line 11
    move-result-object v4

    .line 12
    instance-of p1, v4, Ls3;

    .line 13
    .line 14
    if-eqz p1, :cond_1

    .line 15
    .line 16
    move-object p1, v4

    .line 17
    check-cast p1, Ls3;

    .line 18
    .line 19
    iget-boolean v0, p1, Ls3;->b:Z

    .line 20
    .line 21
    if-eqz v0, :cond_0

    .line 22
    .line 23
    :goto_1
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 24
    .line 25
    sget-wide v2, Lj6;->c:J

    .line 26
    .line 27
    move-object v1, p0

    .line 28
    invoke-virtual/range {v0 .. v5}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 29
    .line 30
    .line 31
    move-result p0

    .line 32
    if-nez p0, :cond_4

    .line 33
    .line 34
    invoke-virtual {v0, v1, v2, v3}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 35
    .line 36
    .line 37
    move-result-object p0

    .line 38
    if-ne p0, v4, :cond_2

    .line 39
    .line 40
    move-object p0, v1

    .line 41
    goto :goto_1

    .line 42
    :cond_0
    move-object v1, p0

    .line 43
    invoke-virtual {v1, p1}, Lj6;->N(Ls3;)V

    .line 44
    .line 45
    .line 46
    goto :goto_2

    .line 47
    :cond_1
    move-object v1, p0

    .line 48
    instance-of p0, v4, Ls5;

    .line 49
    .line 50
    sget-object p1, Lz6;->b:Lz6;

    .line 51
    .line 52
    const/4 v0, 0x0

    .line 53
    if-eqz p0, :cond_a

    .line 54
    .line 55
    move-object p0, v4

    .line 56
    check-cast p0, Ls5;

    .line 57
    .line 58
    invoke-interface {p0}, Ls5;->d()Lx6;

    .line 59
    .line 60
    .line 61
    move-result-object p0

    .line 62
    if-nez p0, :cond_3

    .line 63
    .line 64
    check-cast v4, Lf6;

    .line 65
    .line 66
    invoke-virtual {v1, v4}, Lj6;->O(Lf6;)V

    .line 67
    .line 68
    .line 69
    :cond_2
    :goto_2
    move-object p0, v1

    .line 70
    goto :goto_0

    .line 71
    :cond_3
    const/4 v2, 0x7

    .line 72
    invoke-virtual {p0, v5, v2}, Lo6;->e(Lo6;I)Z

    .line 73
    .line 74
    .line 75
    move-result v2

    .line 76
    if-eqz v2, :cond_5

    .line 77
    .line 78
    :cond_4
    return-object v5

    .line 79
    :cond_5
    const/4 v2, 0x3

    .line 80
    invoke-virtual {p0, v5, v2}, Lo6;->e(Lo6;I)Z

    .line 81
    .line 82
    .line 83
    move-result p0

    .line 84
    invoke-virtual {v1}, Lj6;->C()Ljava/lang/Object;

    .line 85
    .line 86
    .line 87
    move-result-object v1

    .line 88
    instance-of v2, v1, Li6;

    .line 89
    .line 90
    if-eqz v2, :cond_6

    .line 91
    .line 92
    check-cast v1, Li6;

    .line 93
    .line 94
    invoke-virtual {v1}, Li6;->c()Ljava/lang/Throwable;

    .line 95
    .line 96
    .line 97
    move-result-object v0

    .line 98
    goto :goto_4

    .line 99
    :cond_6
    sget-boolean v2, La3;->a:Z

    .line 100
    .line 101
    instance-of v2, v1, La1;

    .line 102
    .line 103
    if-eqz v2, :cond_7

    .line 104
    .line 105
    check-cast v1, La1;

    .line 106
    .line 107
    goto :goto_3

    .line 108
    :cond_7
    move-object v1, v0

    .line 109
    :goto_3
    if-eqz v1, :cond_8

    .line 110
    .line 111
    iget-object v0, v1, La1;->a:Ljava/lang/Throwable;

    .line 112
    .line 113
    :cond_8
    :goto_4
    invoke-virtual {v5, v0}, Li0;->n(Ljava/lang/Throwable;)V

    .line 114
    .line 115
    .line 116
    if-eqz p0, :cond_9

    .line 117
    .line 118
    sget-boolean p0, La3;->a:Z

    .line 119
    .line 120
    return-object v5

    .line 121
    :cond_9
    return-object p1

    .line 122
    :cond_a
    invoke-virtual {v1}, Lj6;->C()Ljava/lang/Object;

    .line 123
    .line 124
    .line 125
    move-result-object p0

    .line 126
    instance-of v1, p0, La1;

    .line 127
    .line 128
    if-eqz v1, :cond_b

    .line 129
    .line 130
    check-cast p0, La1;

    .line 131
    .line 132
    goto :goto_5

    .line 133
    :cond_b
    move-object p0, v0

    .line 134
    :goto_5
    if-eqz p0, :cond_c

    .line 135
    .line 136
    iget-object v0, p0, La1;->a:Ljava/lang/Throwable;

    .line 137
    .line 138
    :cond_c
    invoke-virtual {v5, v0}, Li0;->n(Ljava/lang/Throwable;)V

    .line 139
    .line 140
    .line 141
    return-object p1
.end method

.method public final n(Ll1;)Ll1;
    .registers 2

    .line 1
    invoke-static {p0, p1}, Lc3;->f(Lj1;Ll1;)Ll1;

    .line 2
    .line 3
    .line 4
    move-result-object p0

    .line 5
    return-object p0
.end method

.method public s(Ljava/lang/Object;)V
    .registers 2

    .line 1
    return-void
.end method

.method public final start()Z
    .registers 3

    .line 1
    :cond_0
    invoke-virtual {p0}, Lj6;->C()Ljava/lang/Object;

    .line 2
    .line 3
    .line 4
    move-result-object v0

    .line 5
    invoke-virtual {p0, v0}, Lj6;->P(Ljava/lang/Object;)I

    .line 6
    .line 7
    .line 8
    move-result v0

    .line 9
    if-eqz v0, :cond_1

    .line 10
    .line 11
    const/4 v1, 0x1

    .line 12
    if-ne v0, v1, :cond_0

    .line 13
    .line 14
    return v1

    .line 15
    :cond_1
    const/4 p0, 0x0

    .line 16
    return p0
.end method

.method public t(Ljava/lang/Object;)V
    .registers 2

    .line 1
    invoke-virtual {p0, p1}, Lj6;->s(Ljava/lang/Object;)V

    .line 2
    .line 3
    .line 4
    return-void
.end method

.method public final toString()Ljava/lang/String;
    .registers 4

    .line 1
    new-instance v0, Ljava/lang/StringBuilder;

    .line 2
    .line 3
    new-instance v1, Ljava/lang/StringBuilder;

    .line 4
    .line 5
    invoke-virtual {p0}, Lj6;->I()Ljava/lang/String;

    .line 6
    .line 7
    .line 8
    move-result-object v2

    .line 9
    invoke-direct {v1, v2}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 10
    .line 11
    .line 12
    const/16 v2, 0x7b

    .line 13
    .line 14
    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;

    .line 15
    .line 16
    .line 17
    invoke-virtual {p0}, Lj6;->C()Ljava/lang/Object;

    .line 18
    .line 19
    .line 20
    move-result-object v2

    .line 21
    invoke-static {v2}, Lj6;->Q(Ljava/lang/Object;)Ljava/lang/String;

    .line 22
    .line 23
    .line 24
    move-result-object v2

    .line 25
    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 26
    .line 27
    .line 28
    const/16 v2, 0x7d

    .line 29
    .line 30
    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;

    .line 31
    .line 32
    .line 33
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 34
    .line 35
    .line 36
    move-result-object v1

    .line 37
    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 38
    .line 39
    .line 40
    const/16 v1, 0x40

    .line 41
    .line 42
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;

    .line 43
    .line 44
    .line 45
    invoke-static {p0}, Lc3;->d(Ljava/lang/Object;)Ljava/lang/String;

    .line 46
    .line 47
    .line 48
    move-result-object p0

    .line 49
    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 50
    .line 51
    .line 52
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 53
    .line 54
    .line 55
    move-result-object p0

    .line 56
    return-object p0
.end method

.method public final u(Ljava/lang/Object;)Z
    .registers 14

    .line 1
    const/4 v0, 0x0

    .line 2
    move-object v1, v0

    .line 3
    :goto_0
    invoke-virtual {p0}, Lj6;->C()Ljava/lang/Object;

    .line 4
    .line 5
    .line 6
    move-result-object v2

    .line 7
    instance-of v3, v2, Li6;

    .line 8
    .line 9
    const/4 v4, 0x1

    .line 10
    const/4 v5, 0x0

    .line 11
    if-eqz v3, :cond_5

    .line 12
    .line 13
    monitor-enter v2

    .line 14
    :try_start_0
    move-object v3, v2

    .line 15
    check-cast v3, Li6;

    .line 16
    .line 17
    sget-object v6, Li;->a:Lsun/misc/Unsafe;

    .line 18
    .line 19
    sget-wide v7, Li6;->c:J

    .line 20
    .line 21
    invoke-virtual {v6, v3, v7, v8}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 22
    .line 23
    .line 24
    move-result-object v3

    .line 25
    sget-object v6, Ly8;->f:Lp2;

    .line 26
    .line 27
    if-ne v3, v6, :cond_0

    .line 28
    .line 29
    move v3, v4

    .line 30
    goto :goto_1

    .line 31
    :cond_0
    move v3, v5

    .line 32
    :goto_1
    if-eqz v3, :cond_1

    .line 33
    .line 34
    sget-object p1, Ly8;->e:Lp2;
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 35
    .line 36
    monitor-exit v2

    .line 37
    :goto_2
    move-object v7, p0

    .line 38
    goto/16 :goto_5

    .line 39
    .line 40
    :cond_1
    :try_start_1
    move-object v3, v2

    .line 41
    check-cast v3, Li6;

    .line 42
    .line 43
    invoke-virtual {v3}, Li6;->e()Z

    .line 44
    .line 45
    .line 46
    move-result v3

    .line 47
    if-nez v1, :cond_2

    .line 48
    .line 49
    invoke-virtual {p0, p1}, Lj6;->y(Ljava/lang/Object;)Ljava/lang/Throwable;

    .line 50
    .line 51
    .line 52
    move-result-object v1

    .line 53
    :cond_2
    move-object p1, v2

    .line 54
    check-cast p1, Li6;

    .line 55
    .line 56
    invoke-virtual {p1, v1}, Li6;->b(Ljava/lang/Throwable;)V

    .line 57
    .line 58
    .line 59
    move-object p1, v2

    .line 60
    check-cast p1, Li6;

    .line 61
    .line 62
    invoke-virtual {p1}, Li6;->c()Ljava/lang/Throwable;

    .line 63
    .line 64
    .line 65
    move-result-object p1
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_0

    .line 66
    if-nez v3, :cond_3

    .line 67
    .line 68
    move-object v0, p1

    .line 69
    :cond_3
    monitor-exit v2

    .line 70
    if-eqz v0, :cond_4

    .line 71
    .line 72
    check-cast v2, Li6;

    .line 73
    .line 74
    iget-object p1, v2, Li6;->b:Lx6;

    .line 75
    .line 76
    invoke-virtual {p0, p1, v0}, Lj6;->K(Lx6;Ljava/lang/Throwable;)V

    .line 77
    .line 78
    .line 79
    :cond_4
    sget-object p1, Ly8;->b:Lp2;

    .line 80
    .line 81
    goto :goto_2

    .line 82
    :catchall_0
    move-exception v0

    .line 83
    move-object p0, v0

    .line 84
    monitor-exit v2

    .line 85
    throw p0

    .line 86
    :cond_5
    instance-of v3, v2, Ls5;

    .line 87
    .line 88
    if-eqz v3, :cond_c

    .line 89
    .line 90
    if-nez v1, :cond_6

    .line 91
    .line 92
    invoke-virtual {p0, p1}, Lj6;->y(Ljava/lang/Object;)Ljava/lang/Throwable;

    .line 93
    .line 94
    .line 95
    move-result-object v1

    .line 96
    :cond_6
    move-object v10, v2

    .line 97
    check-cast v10, Ls5;

    .line 98
    .line 99
    invoke-interface {v10}, Ls5;->a()Z

    .line 100
    .line 101
    .line 102
    move-result v3

    .line 103
    if-eqz v3, :cond_9

    .line 104
    .line 105
    sget-boolean v2, La3;->a:Z

    .line 106
    .line 107
    invoke-virtual {p0, v10}, Lj6;->B(Ls5;)Lx6;

    .line 108
    .line 109
    .line 110
    move-result-object v3

    .line 111
    if-nez v3, :cond_7

    .line 112
    .line 113
    move-object v7, p0

    .line 114
    goto :goto_4

    .line 115
    :cond_7
    new-instance v11, Li6;

    .line 116
    .line 117
    invoke-direct {v11, v3, v1}, Li6;-><init>(Lx6;Ljava/lang/Throwable;)V

    .line 118
    .line 119
    .line 120
    :goto_3
    sget-object v6, Li;->a:Lsun/misc/Unsafe;

    .line 121
    .line 122
    sget-wide v8, Lj6;->c:J

    .line 123
    .line 124
    move-object v7, p0

    .line 125
    invoke-virtual/range {v6 .. v11}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 126
    .line 127
    .line 128
    move-result p0

    .line 129
    if-eqz p0, :cond_8

    .line 130
    .line 131
    invoke-virtual {v7, v3, v1}, Lj6;->K(Lx6;Ljava/lang/Throwable;)V

    .line 132
    .line 133
    .line 134
    sget-object p1, Ly8;->b:Lp2;

    .line 135
    .line 136
    goto :goto_5

    .line 137
    :cond_8
    invoke-virtual {v6, v7, v8, v9}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 138
    .line 139
    .line 140
    move-result-object p0

    .line 141
    if-ne p0, v10, :cond_a

    .line 142
    .line 143
    move-object p0, v7

    .line 144
    goto :goto_3

    .line 145
    :cond_9
    move-object v7, p0

    .line 146
    new-instance p0, La1;

    .line 147
    .line 148
    invoke-direct {p0, v1, v5}, La1;-><init>(Ljava/lang/Throwable;Z)V

    .line 149
    .line 150
    .line 151
    invoke-virtual {v7, v2, p0}, Lj6;->R(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;

    .line 152
    .line 153
    .line 154
    move-result-object p0

    .line 155
    sget-object v3, Ly8;->b:Lp2;

    .line 156
    .line 157
    if-eq p0, v3, :cond_b

    .line 158
    .line 159
    sget-object v2, Ly8;->d:Lp2;

    .line 160
    .line 161
    if-eq p0, v2, :cond_a

    .line 162
    .line 163
    move-object p1, p0

    .line 164
    goto :goto_5

    .line 165
    :cond_a
    :goto_4
    move-object p0, v7

    .line 166
    goto/16 :goto_0

    .line 167
    .line 168
    :cond_b
    const-string p0, "Cannot happen in "

    .line 169
    .line 170
    invoke-static {p0, v2}, Lq;->d(Ljava/lang/String;Ljava/lang/Object;)V

    .line 171
    .line 172
    .line 173
    return v5

    .line 174
    :cond_c
    move-object v7, p0

    .line 175
    sget-object p1, Ly8;->e:Lp2;

    .line 176
    .line 177
    :goto_5
    sget-object p0, Ly8;->b:Lp2;

    .line 178
    .line 179
    if-eq p1, p0, :cond_d

    .line 180
    .line 181
    sget-object p0, Ly8;->c:Lp2;

    .line 182
    .line 183
    if-ne p1, p0, :cond_e

    .line 184
    .line 185
    :cond_d
    return v4

    .line 186
    :cond_e
    sget-object p0, Ly8;->e:Lp2;

    .line 187
    .line 188
    if-ne p1, p0, :cond_f

    .line 189
    .line 190
    return v5

    .line 191
    :cond_f
    invoke-virtual {v7, p1}, Lj6;->s(Ljava/lang/Object;)V

    .line 192
    .line 193
    .line 194
    return v4
.end method

.method public final v(Ljava/lang/Throwable;)Z
    .registers 6

    .line 1
    invoke-virtual {p0}, Lj6;->G()Z

    .line 2
    .line 3
    .line 4
    move-result v0

    .line 5
    if-nez v0, :cond_0

    .line 6
    .line 7
    instance-of v0, p1, Ljava/util/concurrent/CancellationException;

    .line 8
    .line 9
    sget-object v1, Li;->a:Lsun/misc/Unsafe;

    .line 10
    .line 11
    sget-wide v2, Lj6;->b:J

    .line 12
    .line 13
    invoke-virtual {v1, p0, v2, v3}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 14
    .line 15
    .line 16
    move-result-object p0

    .line 17
    check-cast p0, Lh0;

    .line 18
    .line 19
    if-eqz p0, :cond_1

    .line 20
    .line 21
    sget-object v1, Lz6;->b:Lz6;

    .line 22
    .line 23
    if-eq p0, v1, :cond_1

    .line 24
    .line 25
    invoke-interface {p0, p1}, Lh0;->c(Ljava/lang/Throwable;)Z

    .line 26
    .line 27
    .line 28
    move-result p0

    .line 29
    if-nez p0, :cond_0

    .line 30
    .line 31
    if-nez v0, :cond_0

    .line 32
    .line 33
    const/4 p0, 0x0

    .line 34
    return p0

    .line 35
    :cond_0
    const/4 p0, 0x1

    .line 36
    return p0

    .line 37
    :cond_1
    return v0
.end method

.method public final w()Ljava/lang/String;
    .registers 2

    .line 1
    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 2
    .line 3
    .line 4
    move-result-object p0

    .line 5
    invoke-virtual {p0}, Ljava/lang/Class;->getSimpleName()Ljava/lang/String;

    .line 6
    .line 7
    .line 8
    move-result-object p0

    .line 9
    const-string v0, " was cancelled"

    .line 10
    .line 11
    invoke-virtual {p0, v0}, Ljava/lang/String;->concat(Ljava/lang/String;)Ljava/lang/String;

    .line 12
    .line 13
    .line 14
    move-result-object p0

    .line 15
    return-object p0
.end method

.method public final x(Ls5;Ljava/lang/Object;)V
    .registers 9

    .line 1
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 2
    .line 3
    sget-wide v1, Lj6;->b:J

    .line 4
    .line 5
    invoke-virtual {v0, p0, v1, v2}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 6
    .line 7
    .line 8
    move-result-object v3

    .line 9
    check-cast v3, Lh0;

    .line 10
    .line 11
    if-eqz v3, :cond_0

    .line 12
    .line 13
    invoke-interface {v3}, Lo3;->b()V

    .line 14
    .line 15
    .line 16
    sget-object v3, Lz6;->b:Lz6;

    .line 17
    .line 18
    invoke-virtual {v0, p0, v1, v2, v3}, Lsun/misc/Unsafe;->putObjectVolatile(Ljava/lang/Object;JLjava/lang/Object;)V

    .line 19
    .line 20
    .line 21
    :cond_0
    instance-of v0, p2, La1;

    .line 22
    .line 23
    const/4 v1, 0x0

    .line 24
    if-eqz v0, :cond_1

    .line 25
    .line 26
    check-cast p2, La1;

    .line 27
    .line 28
    goto :goto_0

    .line 29
    :cond_1
    move-object p2, v1

    .line 30
    :goto_0
    if-eqz p2, :cond_2

    .line 31
    .line 32
    iget-object p2, p2, La1;->a:Ljava/lang/Throwable;

    .line 33
    .line 34
    goto :goto_1

    .line 35
    :cond_2
    move-object p2, v1

    .line 36
    :goto_1
    instance-of v0, p1, Lf6;

    .line 37
    .line 38
    const-string v2, " for "

    .line 39
    .line 40
    const-string v3, "Exception in completion handler "

    .line 41
    .line 42
    if-eqz v0, :cond_3

    .line 43
    .line 44
    :try_start_0
    move-object v0, p1

    .line 45
    check-cast v0, Lf6;

    .line 46
    .line 47
    invoke-virtual {v0, p2}, Lf6;->n(Ljava/lang/Throwable;)V
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 48
    .line 49
    .line 50
    return-void

    .line 51
    :catchall_0
    move-exception p2

    .line 52
    new-instance v0, Lb1;

    .line 53
    .line 54
    new-instance v1, Ljava/lang/StringBuilder;

    .line 55
    .line 56
    invoke-direct {v1, v3}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 57
    .line 58
    .line 59
    invoke-virtual {v1, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 60
    .line 61
    .line 62
    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 63
    .line 64
    .line 65
    invoke-virtual {v1, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 66
    .line 67
    .line 68
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 69
    .line 70
    .line 71
    move-result-object p1

    .line 72
    invoke-direct {v0, p1, p2}, Ljava/lang/RuntimeException;-><init>(Ljava/lang/String;Ljava/lang/Throwable;)V

    .line 73
    .line 74
    .line 75
    invoke-virtual {p0, v0}, Lj6;->E(Lb1;)V

    .line 76
    .line 77
    .line 78
    goto :goto_4

    .line 79
    :cond_3
    invoke-interface {p1}, Ls5;->d()Lx6;

    .line 80
    .line 81
    .line 82
    move-result-object p1

    .line 83
    if-eqz p1, :cond_7

    .line 84
    .line 85
    new-instance v0, Lm6;

    .line 86
    .line 87
    const/4 v4, 0x1

    .line 88
    invoke-direct {v0, v4}, Lm6;-><init>(I)V

    .line 89
    .line 90
    .line 91
    invoke-virtual {p1, v0, v4}, Lo6;->e(Lo6;I)Z

    .line 92
    .line 93
    .line 94
    invoke-virtual {p1}, Lo6;->h()Ljava/lang/Object;

    .line 95
    .line 96
    .line 97
    move-result-object v0

    .line 98
    invoke-virtual {v0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 99
    .line 100
    .line 101
    check-cast v0, Lo6;

    .line 102
    .line 103
    :goto_2
    invoke-virtual {v0, p1}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z

    .line 104
    .line 105
    .line 106
    move-result v4

    .line 107
    if-nez v4, :cond_6

    .line 108
    .line 109
    instance-of v4, v0, Lf6;

    .line 110
    .line 111
    if-eqz v4, :cond_5

    .line 112
    .line 113
    :try_start_1
    move-object v4, v0

    .line 114
    check-cast v4, Lf6;

    .line 115
    .line 116
    invoke-virtual {v4, p2}, Lf6;->n(Ljava/lang/Throwable;)V
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_1

    .line 117
    .line 118
    .line 119
    goto :goto_3

    .line 120
    :catchall_1
    move-exception v4

    .line 121
    if-eqz v1, :cond_4

    .line 122
    .line 123
    invoke-static {v1, v4}, Lc3;->a(Ljava/lang/Throwable;Ljava/lang/Throwable;)V

    .line 124
    .line 125
    .line 126
    goto :goto_3

    .line 127
    :cond_4
    new-instance v1, Lb1;

    .line 128
    .line 129
    new-instance v5, Ljava/lang/StringBuilder;

    .line 130
    .line 131
    invoke-direct {v5, v3}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 132
    .line 133
    .line 134
    invoke-virtual {v5, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 135
    .line 136
    .line 137
    invoke-virtual {v5, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 138
    .line 139
    .line 140
    invoke-virtual {v5, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 141
    .line 142
    .line 143
    invoke-virtual {v5}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 144
    .line 145
    .line 146
    move-result-object v5

    .line 147
    invoke-direct {v1, v5, v4}, Ljava/lang/RuntimeException;-><init>(Ljava/lang/String;Ljava/lang/Throwable;)V

    .line 148
    .line 149
    .line 150
    :cond_5
    :goto_3
    invoke-virtual {v0}, Lo6;->i()Lo6;

    .line 151
    .line 152
    .line 153
    move-result-object v0

    .line 154
    goto :goto_2

    .line 155
    :cond_6
    if-eqz v1, :cond_7

    .line 156
    .line 157
    invoke-virtual {p0, v1}, Lj6;->E(Lb1;)V

    .line 158
    .line 159
    .line 160
    :cond_7
    :goto_4
    return-void
.end method

.method public final y(Ljava/lang/Object;)Ljava/lang/Throwable;
    .registers 5

    .line 1
    instance-of p0, p1, Ljava/lang/Throwable;

    .line 2
    .line 3
    if-eqz p0, :cond_0

    .line 4
    .line 5
    check-cast p1, Ljava/lang/Throwable;

    .line 6
    .line 7
    return-object p1

    .line 8
    :cond_0
    check-cast p1, Lj6;

    .line 9
    .line 10
    invoke-virtual {p1}, Lj6;->C()Ljava/lang/Object;

    .line 11
    .line 12
    .line 13
    move-result-object p0

    .line 14
    instance-of v0, p0, Li6;

    .line 15
    .line 16
    const/4 v1, 0x0

    .line 17
    if-eqz v0, :cond_1

    .line 18
    .line 19
    move-object v0, p0

    .line 20
    check-cast v0, Li6;

    .line 21
    .line 22
    invoke-virtual {v0}, Li6;->c()Ljava/lang/Throwable;

    .line 23
    .line 24
    .line 25
    move-result-object v0

    .line 26
    goto :goto_0

    .line 27
    :cond_1
    instance-of v0, p0, La1;

    .line 28
    .line 29
    if-eqz v0, :cond_2

    .line 30
    .line 31
    move-object v0, p0

    .line 32
    check-cast v0, La1;

    .line 33
    .line 34
    iget-object v0, v0, La1;->a:Ljava/lang/Throwable;

    .line 35
    .line 36
    goto :goto_0

    .line 37
    :cond_2
    instance-of v0, p0, Ls5;

    .line 38
    .line 39
    if-nez v0, :cond_5

    .line 40
    .line 41
    move-object v0, v1

    .line 42
    :goto_0
    instance-of v2, v0, Ljava/util/concurrent/CancellationException;

    .line 43
    .line 44
    if-eqz v2, :cond_3

    .line 45
    .line 46
    move-object v1, v0

    .line 47
    check-cast v1, Ljava/util/concurrent/CancellationException;

    .line 48
    .line 49
    :cond_3
    if-nez v1, :cond_4

    .line 50
    .line 51
    new-instance v1, Ld6;

    .line 52
    .line 53
    invoke-static {p0}, Lj6;->Q(Ljava/lang/Object;)Ljava/lang/String;

    .line 54
    .line 55
    .line 56
    move-result-object p0

    .line 57
    const-string v2, "Parent job is "

    .line 58
    .line 59
    invoke-virtual {v2, p0}, Ljava/lang/String;->concat(Ljava/lang/String;)Ljava/lang/String;

    .line 60
    .line 61
    .line 62
    move-result-object p0

    .line 63
    invoke-direct {v1, p0, v0, p1}, Ld6;-><init>(Ljava/lang/String;Ljava/lang/Throwable;Lc6;)V

    .line 64
    .line 65
    .line 66
    :cond_4
    return-object v1

    .line 67
    :cond_5
    const-string p1, "Cannot be cancelling child in this state: "

    .line 68
    .line 69
    invoke-static {p1, p0}, Lq;->d(Ljava/lang/String;Ljava/lang/Object;)V

    .line 70
    .line 71
    .line 72
    return-object v1
.end method

.method public final z(Li6;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 11

    .line 1
    sget-boolean v0, La3;->a:Z

    .line 2
    .line 3
    instance-of v0, p2, La1;

    .line 4
    .line 5
    const/4 v1, 0x0

    .line 6
    if-eqz v0, :cond_0

    .line 7
    .line 8
    move-object v0, p2

    .line 9
    check-cast v0, La1;

    .line 10
    .line 11
    goto :goto_0

    .line 12
    :cond_0
    move-object v0, v1

    .line 13
    :goto_0
    if-eqz v0, :cond_1

    .line 14
    .line 15
    iget-object v1, v0, La1;->a:Ljava/lang/Throwable;

    .line 16
    .line 17
    :cond_1
    monitor-enter p1

    .line 18
    :try_start_0
    invoke-virtual {p1}, Li6;->e()Z

    .line 19
    .line 20
    .line 21
    invoke-virtual {p1, v1}, Li6;->f(Ljava/lang/Throwable;)Ljava/util/ArrayList;

    .line 22
    .line 23
    .line 24
    move-result-object v0

    .line 25
    invoke-virtual {p0, p1, v0}, Lj6;->A(Li6;Ljava/util/ArrayList;)Ljava/lang/Throwable;

    .line 26
    .line 27
    .line 28
    move-result-object v2
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_1

    .line 29
    if-eqz v2, :cond_2

    .line 30
    .line 31
    :try_start_1
    invoke-static {v2, v0}, Lj6;->r(Ljava/lang/Throwable;Ljava/util/ArrayList;)V
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_0

    .line 32
    .line 33
    .line 34
    goto :goto_1

    .line 35
    :catchall_0
    move-exception v0

    .line 36
    move-object p0, v0

    .line 37
    move-object v6, p1

    .line 38
    goto :goto_3

    .line 39
    :cond_2
    :goto_1
    monitor-exit p1

    .line 40
    if-eqz v2, :cond_3

    .line 41
    .line 42
    if-eq v2, v1, :cond_3

    .line 43
    .line 44
    new-instance p2, La1;

    .line 45
    .line 46
    const/4 v0, 0x0

    .line 47
    invoke-direct {p2, v2, v0}, La1;-><init>(Ljava/lang/Throwable;Z)V

    .line 48
    .line 49
    .line 50
    :cond_3
    if-eqz v2, :cond_5

    .line 51
    .line 52
    invoke-virtual {p0, v2}, Lj6;->v(Ljava/lang/Throwable;)Z

    .line 53
    .line 54
    .line 55
    move-result v0

    .line 56
    if-nez v0, :cond_4

    .line 57
    .line 58
    invoke-virtual {p0, v2}, Lj6;->D(Ljava/lang/Throwable;)Z

    .line 59
    .line 60
    .line 61
    move-result v0

    .line 62
    if-eqz v0, :cond_5

    .line 63
    .line 64
    :cond_4
    invoke-virtual {p2}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 65
    .line 66
    .line 67
    move-object v2, p2

    .line 68
    check-cast v2, La1;

    .line 69
    .line 70
    sget-object v1, Li;->a:Lsun/misc/Unsafe;

    .line 71
    .line 72
    sget-wide v3, La1;->b:J

    .line 73
    .line 74
    const/4 v5, 0x0

    .line 75
    const/4 v6, 0x1

    .line 76
    invoke-virtual/range {v1 .. v6}, Lsun/misc/Unsafe;->compareAndSwapInt(Ljava/lang/Object;JII)Z

    .line 77
    .line 78
    .line 79
    :cond_5
    invoke-virtual {p0, p2}, Lj6;->L(Ljava/lang/Object;)V

    .line 80
    .line 81
    .line 82
    instance-of v0, p2, Ls5;

    .line 83
    .line 84
    if-eqz v0, :cond_6

    .line 85
    .line 86
    new-instance v0, Lt5;

    .line 87
    .line 88
    move-object v1, p2

    .line 89
    check-cast v1, Ls5;

    .line 90
    .line 91
    invoke-direct {v0, v1}, Lt5;-><init>(Ls5;)V

    .line 92
    .line 93
    .line 94
    move-object v7, v0

    .line 95
    goto :goto_2

    .line 96
    :cond_6
    move-object v7, p2

    .line 97
    :goto_2
    sget-object v2, Li;->a:Lsun/misc/Unsafe;

    .line 98
    .line 99
    sget-wide v4, Lj6;->c:J

    .line 100
    .line 101
    move-object v3, p0

    .line 102
    move-object v6, p1

    .line 103
    invoke-virtual/range {v2 .. v7}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 104
    .line 105
    .line 106
    move-result p0

    .line 107
    if-nez p0, :cond_7

    .line 108
    .line 109
    invoke-virtual {v2, v3, v4, v5}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 110
    .line 111
    .line 112
    move-result-object p0

    .line 113
    if-eq p0, v6, :cond_8

    .line 114
    .line 115
    :cond_7
    sget-boolean p0, La3;->a:Z

    .line 116
    .line 117
    invoke-virtual {v3, v6, p2}, Lj6;->x(Ls5;Ljava/lang/Object;)V

    .line 118
    .line 119
    .line 120
    return-object p2

    .line 121
    :cond_8
    move-object p0, v3

    .line 122
    move-object p1, v6

    .line 123
    goto :goto_2

    .line 124
    :catchall_1
    move-exception v0

    .line 125
    move-object v6, p1

    .line 126
    move-object p0, v0

    .line 127
    :goto_3
    monitor-exit v6

    .line 128
    throw p0
.end method
