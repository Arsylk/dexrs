.class public final Lt1;
.super Ljava/lang/Thread;
.source "r8-map-id-d7e70f5f5328aa3d107365cfdb4ad048c82b029c680380c58b027c143902cb4c"


# static fields
.field public static final synthetic j:Ljava/util/concurrent/atomic/AtomicIntegerFieldUpdater;

.field public static final synthetic k:J


# instance fields
.field public final b:Lg9;

.field public final c:Lg7;

.field public d:Lu1;

.field public e:J

.field public f:J

.field public g:I

.field public h:Z

.field public final synthetic i:Lv1;

.field private volatile indexInArray:I

.field private volatile nextParkedWorker:Ljava/lang/Object;

.field private volatile synthetic workerCtl$volatile:I


# direct methods
.method static constructor <clinit>()V
    .registers 3

    .line 1
    const-class v0, Lt1;

    .line 2
    .line 3
    const-string v1, "workerCtl$volatile"

    .line 4
    .line 5
    invoke-static {v0, v1}, Ljava/util/concurrent/atomic/AtomicIntegerFieldUpdater;->newUpdater(Ljava/lang/Class;Ljava/lang/String;)Ljava/util/concurrent/atomic/AtomicIntegerFieldUpdater;

    .line 6
    .line 7
    .line 8
    move-result-object v2

    .line 9
    sput-object v2, Lt1;->j:Ljava/util/concurrent/atomic/AtomicIntegerFieldUpdater;

    .line 10
    .line 11
    sget-object v2, Li;->a:Lsun/misc/Unsafe;

    .line 12
    .line 13
    invoke-virtual {v0, v1}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;

    .line 14
    .line 15
    .line 16
    move-result-object v0

    .line 17
    invoke-virtual {v2, v0}, Lsun/misc/Unsafe;->objectFieldOffset(Ljava/lang/reflect/Field;)J

    .line 18
    .line 19
    .line 20
    move-result-wide v0

    .line 21
    sput-wide v0, Lt1;->k:J

    .line 22
    .line 23
    return-void
.end method

.method public constructor <init>(Lv1;I)V
    .registers 5

    .line 1
    iput-object p1, p0, Lt1;->i:Lv1;

    .line 2
    .line 3
    invoke-direct {p0}, Ljava/lang/Thread;-><init>()V

    .line 4
    .line 5
    .line 6
    const/4 p1, 0x1

    .line 7
    invoke-virtual {p0, p1}, Ljava/lang/Thread;->setDaemon(Z)V

    .line 8
    .line 9
    .line 10
    const-class p1, Lv1;

    .line 11
    .line 12
    invoke-virtual {p1}, Ljava/lang/Class;->getClassLoader()Ljava/lang/ClassLoader;

    .line 13
    .line 14
    .line 15
    move-result-object p1

    .line 16
    invoke-virtual {p0, p1}, Ljava/lang/Thread;->setContextClassLoader(Ljava/lang/ClassLoader;)V

    .line 17
    .line 18
    .line 19
    new-instance p1, Lg9;

    .line 20
    .line 21
    invoke-direct {p1}, Lg9;-><init>()V

    .line 22
    .line 23
    .line 24
    iput-object p1, p0, Lt1;->b:Lg9;

    .line 25
    .line 26
    new-instance p1, Lg7;

    .line 27
    .line 28
    invoke-direct {p1}, Ljava/lang/Object;-><init>()V

    .line 29
    .line 30
    .line 31
    iput-object p1, p0, Lt1;->c:Lg7;

    .line 32
    .line 33
    sget-object p1, Lu1;->e:Lu1;

    .line 34
    .line 35
    iput-object p1, p0, Lt1;->d:Lu1;

    .line 36
    .line 37
    sget-object p1, Lv1;->j:Lp2;

    .line 38
    .line 39
    iput-object p1, p0, Lt1;->nextParkedWorker:Ljava/lang/Object;

    .line 40
    .line 41
    invoke-static {}, Ljava/lang/System;->nanoTime()J

    .line 42
    .line 43
    .line 44
    move-result-wide v0

    .line 45
    long-to-int p1, v0

    .line 46
    if-nez p1, :cond_0

    .line 47
    .line 48
    const/16 p1, 0x2a

    .line 49
    .line 50
    :cond_0
    iput p1, p0, Lt1;->g:I

    .line 51
    .line 52
    invoke-virtual {p0, p2}, Lt1;->f(I)V

    .line 53
    .line 54
    .line 55
    return-void
.end method


# virtual methods
.method public final a(Z)Lp8;
    .registers 13

    .line 1
    iget-object v0, p0, Lt1;->d:Lu1;

    .line 2
    .line 3
    iget-object v2, p0, Lt1;->i:Lv1;

    .line 4
    .line 5
    const/4 v7, 0x0

    .line 6
    const/4 v8, 0x1

    .line 7
    iget-object v9, p0, Lt1;->b:Lg9;

    .line 8
    .line 9
    sget-object v10, Lu1;->b:Lu1;

    .line 10
    .line 11
    if-eq v0, v10, :cond_6

    .line 12
    .line 13
    sget-object v0, Lv1;->i:Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;

    .line 14
    .line 15
    :cond_0
    invoke-virtual {v0, v2}, Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;->get(Ljava/lang/Object;)J

    .line 16
    .line 17
    .line 18
    move-result-wide v3

    .line 19
    const-wide v5, 0x7ffffc0000000000L

    .line 20
    .line 21
    .line 22
    .line 23
    .line 24
    and-long/2addr v5, v3

    .line 25
    const/16 v1, 0x2a

    .line 26
    .line 27
    shr-long/2addr v5, v1

    .line 28
    long-to-int v1, v5

    .line 29
    if-nez v1, :cond_5

    .line 30
    .line 31
    invoke-virtual {v9}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 32
    .line 33
    .line 34
    sget-wide v0, Lg9;->f:J

    .line 35
    .line 36
    sget-object p1, Li;->a:Lsun/misc/Unsafe;

    .line 37
    .line 38
    invoke-virtual {p1, v9, v0, v1}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 39
    .line 40
    .line 41
    move-result-object v0

    .line 42
    check-cast v0, Lp8;

    .line 43
    .line 44
    sget-wide v0, Lg9;->e:J

    .line 45
    .line 46
    invoke-virtual {p1, v9, v0, v1}, Lsun/misc/Unsafe;->getIntVolatile(Ljava/lang/Object;J)I

    .line 47
    .line 48
    .line 49
    move-result v0

    .line 50
    sget-wide v3, Lg9;->g:J

    .line 51
    .line 52
    invoke-virtual {p1, v9, v3, v4}, Lsun/misc/Unsafe;->getIntVolatile(Ljava/lang/Object;J)I

    .line 53
    .line 54
    .line 55
    move-result p1

    .line 56
    :cond_1
    if-eq v0, p1, :cond_2

    .line 57
    .line 58
    sget-object v1, Li;->a:Lsun/misc/Unsafe;

    .line 59
    .line 60
    sget-wide v3, Lg9;->d:J

    .line 61
    .line 62
    invoke-virtual {v1, v9, v3, v4}, Lsun/misc/Unsafe;->getIntVolatile(Ljava/lang/Object;J)I

    .line 63
    .line 64
    .line 65
    move-result v1

    .line 66
    if-eqz v1, :cond_2

    .line 67
    .line 68
    add-int/lit8 p1, p1, -0x1

    .line 69
    .line 70
    invoke-virtual {v9, p1, v8}, Lg9;->d(IZ)Lp8;

    .line 71
    .line 72
    .line 73
    move-result-object v1

    .line 74
    if-eqz v1, :cond_1

    .line 75
    .line 76
    move-object v7, v1

    .line 77
    :cond_2
    if-nez v7, :cond_4

    .line 78
    .line 79
    iget-object p1, v2, Lv1;->g:Lq5;

    .line 80
    .line 81
    invoke-virtual {p1}, Lp6;->d()Ljava/lang/Object;

    .line 82
    .line 83
    .line 84
    move-result-object p1

    .line 85
    check-cast p1, Lp8;

    .line 86
    .line 87
    if-nez p1, :cond_3

    .line 88
    .line 89
    invoke-virtual {p0, v8}, Lt1;->i(I)Lp8;

    .line 90
    .line 91
    .line 92
    move-result-object p0

    .line 93
    return-object p0

    .line 94
    :cond_3
    return-object p1

    .line 95
    :cond_4
    return-object v7

    .line 96
    :cond_5
    const-wide v5, 0x40000000000L

    .line 97
    .line 98
    .line 99
    .line 100
    .line 101
    sub-long v5, v3, v5

    .line 102
    .line 103
    sget-object v1, Lv1;->i:Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;

    .line 104
    .line 105
    invoke-virtual/range {v1 .. v6}, Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;->compareAndSet(Ljava/lang/Object;JJ)Z

    .line 106
    .line 107
    .line 108
    move-result v1

    .line 109
    if-eqz v1, :cond_0

    .line 110
    .line 111
    iput-object v10, p0, Lt1;->d:Lu1;

    .line 112
    .line 113
    :cond_6
    if-eqz p1, :cond_b

    .line 114
    .line 115
    iget p1, v2, Lv1;->b:I

    .line 116
    .line 117
    shl-int/2addr p1, v8

    .line 118
    invoke-virtual {p0, p1}, Lt1;->d(I)I

    .line 119
    .line 120
    .line 121
    move-result p1

    .line 122
    if-eqz p1, :cond_7

    .line 123
    .line 124
    const/4 v8, 0x0

    .line 125
    :cond_7
    if-eqz v8, :cond_8

    .line 126
    .line 127
    invoke-virtual {p0}, Lt1;->e()Lp8;

    .line 128
    .line 129
    .line 130
    move-result-object p1

    .line 131
    if-eqz p1, :cond_8

    .line 132
    .line 133
    return-object p1

    .line 134
    :cond_8
    invoke-virtual {v9}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 135
    .line 136
    .line 137
    sget-object p1, Li;->a:Lsun/misc/Unsafe;

    .line 138
    .line 139
    sget-wide v0, Lg9;->f:J

    .line 140
    .line 141
    invoke-virtual {p1, v9, v0, v1, v7}, Lsun/misc/Unsafe;->getAndSetObject(Ljava/lang/Object;JLjava/lang/Object;)Ljava/lang/Object;

    .line 142
    .line 143
    .line 144
    move-result-object p1

    .line 145
    check-cast p1, Lp8;

    .line 146
    .line 147
    if-nez p1, :cond_9

    .line 148
    .line 149
    invoke-virtual {v9}, Lg9;->c()Lp8;

    .line 150
    .line 151
    .line 152
    move-result-object p1

    .line 153
    :cond_9
    if-eqz p1, :cond_a

    .line 154
    .line 155
    return-object p1

    .line 156
    :cond_a
    if-nez v8, :cond_c

    .line 157
    .line 158
    invoke-virtual {p0}, Lt1;->e()Lp8;

    .line 159
    .line 160
    .line 161
    move-result-object p1

    .line 162
    if-eqz p1, :cond_c

    .line 163
    .line 164
    return-object p1

    .line 165
    :cond_b
    invoke-virtual {p0}, Lt1;->e()Lp8;

    .line 166
    .line 167
    .line 168
    move-result-object p1

    .line 169
    if-eqz p1, :cond_c

    .line 170
    .line 171
    return-object p1

    .line 172
    :cond_c
    const/4 p1, 0x3

    .line 173
    invoke-virtual {p0, p1}, Lt1;->i(I)Lp8;

    .line 174
    .line 175
    .line 176
    move-result-object p0

    .line 177
    return-object p0
.end method

.method public final b()I
    .registers 1

    .line 1
    iget p0, p0, Lt1;->indexInArray:I

    .line 2
    .line 3
    return p0
.end method

.method public final c()Ljava/lang/Object;
    .registers 1

    .line 1
    iget-object p0, p0, Lt1;->nextParkedWorker:Ljava/lang/Object;

    .line 2
    .line 3
    return-object p0
.end method

.method public final d(I)I
    .registers 4

    .line 1
    iget v0, p0, Lt1;->g:I

    .line 2
    .line 3
    shl-int/lit8 v1, v0, 0xd

    .line 4
    .line 5
    xor-int/2addr v0, v1

    .line 6
    shr-int/lit8 v1, v0, 0x11

    .line 7
    .line 8
    xor-int/2addr v0, v1

    .line 9
    shl-int/lit8 v1, v0, 0x5

    .line 10
    .line 11
    xor-int/2addr v0, v1

    .line 12
    iput v0, p0, Lt1;->g:I

    .line 13
    .line 14
    add-int/lit8 p0, p1, -0x1

    .line 15
    .line 16
    and-int v1, p0, p1

    .line 17
    .line 18
    if-nez v1, :cond_0

    .line 19
    .line 20
    and-int/2addr v0, p0

    .line 21
    return v0

    .line 22
    :cond_0
    const p0, 0x7fffffff

    .line 23
    .line 24
    .line 25
    and-int/2addr v0, p0

    .line 26
    rem-int/2addr v0, p1

    .line 27
    return v0
.end method

.method public final e()Lp8;
    .registers 3

    .line 1
    const/4 v0, 0x2

    .line 2
    invoke-virtual {p0, v0}, Lt1;->d(I)I

    .line 3
    .line 4
    .line 5
    move-result v0

    .line 6
    iget-object p0, p0, Lt1;->i:Lv1;

    .line 7
    .line 8
    iget-object v1, p0, Lv1;->g:Lq5;

    .line 9
    .line 10
    iget-object p0, p0, Lv1;->f:Lq5;

    .line 11
    .line 12
    if-nez v0, :cond_1

    .line 13
    .line 14
    invoke-virtual {p0}, Lp6;->d()Ljava/lang/Object;

    .line 15
    .line 16
    .line 17
    move-result-object p0

    .line 18
    check-cast p0, Lp8;

    .line 19
    .line 20
    if-eqz p0, :cond_0

    .line 21
    .line 22
    return-object p0

    .line 23
    :cond_0
    invoke-virtual {v1}, Lp6;->d()Ljava/lang/Object;

    .line 24
    .line 25
    .line 26
    move-result-object p0

    .line 27
    check-cast p0, Lp8;

    .line 28
    .line 29
    return-object p0

    .line 30
    :cond_1
    invoke-virtual {v1}, Lp6;->d()Ljava/lang/Object;

    .line 31
    .line 32
    .line 33
    move-result-object v0

    .line 34
    check-cast v0, Lp8;

    .line 35
    .line 36
    if-eqz v0, :cond_2

    .line 37
    .line 38
    return-object v0

    .line 39
    :cond_2
    invoke-virtual {p0}, Lp6;->d()Ljava/lang/Object;

    .line 40
    .line 41
    .line 42
    move-result-object p0

    .line 43
    check-cast p0, Lp8;

    .line 44
    .line 45
    return-object p0
.end method

.method public final f(I)V
    .registers 4

    .line 1
    new-instance v0, Ljava/lang/StringBuilder;

    .line 2
    .line 3
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    .line 4
    .line 5
    .line 6
    iget-object v1, p0, Lt1;->i:Lv1;

    .line 7
    .line 8
    iget-object v1, v1, Lv1;->e:Ljava/lang/String;

    .line 9
    .line 10
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 11
    .line 12
    .line 13
    const-string v1, "-worker-"

    .line 14
    .line 15
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 16
    .line 17
    .line 18
    if-nez p1, :cond_0

    .line 19
    .line 20
    const-string v1, "TERMINATED"

    .line 21
    .line 22
    goto :goto_0

    .line 23
    :cond_0
    invoke-static {p1}, Ljava/lang/String;->valueOf(I)Ljava/lang/String;

    .line 24
    .line 25
    .line 26
    move-result-object v1

    .line 27
    :goto_0
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 28
    .line 29
    .line 30
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 31
    .line 32
    .line 33
    move-result-object v0

    .line 34
    invoke-virtual {p0, v0}, Ljava/lang/Thread;->setName(Ljava/lang/String;)V

    .line 35
    .line 36
    .line 37
    iput p1, p0, Lt1;->indexInArray:I

    .line 38
    .line 39
    return-void
.end method

.method public final g(Ljava/lang/Object;)V
    .registers 2

    .line 1
    iput-object p1, p0, Lt1;->nextParkedWorker:Ljava/lang/Object;

    .line 2
    .line 3
    return-void
.end method

.method public final h(Lu1;)Z
    .registers 8

    .line 1
    iget-object v0, p0, Lt1;->d:Lu1;

    .line 2
    .line 3
    sget-object v1, Lu1;->b:Lu1;

    .line 4
    .line 5
    if-ne v0, v1, :cond_0

    .line 6
    .line 7
    const/4 v1, 0x1

    .line 8
    goto :goto_0

    .line 9
    :cond_0
    const/4 v1, 0x0

    .line 10
    :goto_0
    if-eqz v1, :cond_1

    .line 11
    .line 12
    sget-object v2, Lv1;->i:Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;

    .line 13
    .line 14
    const-wide v3, 0x40000000000L

    .line 15
    .line 16
    .line 17
    .line 18
    .line 19
    iget-object v5, p0, Lt1;->i:Lv1;

    .line 20
    .line 21
    invoke-virtual {v2, v5, v3, v4}, Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;->addAndGet(Ljava/lang/Object;J)J

    .line 22
    .line 23
    .line 24
    :cond_1
    if-eq v0, p1, :cond_2

    .line 25
    .line 26
    iput-object p1, p0, Lt1;->d:Lu1;

    .line 27
    .line 28
    :cond_2
    return v1
.end method

.method public final i(I)Lp8;
    .registers 31

    .line 1
    move-object/from16 v0, p0

    .line 2
    .line 3
    move/from16 v1, p1

    .line 4
    .line 5
    sget-object v2, Lv1;->i:Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;

    .line 6
    .line 7
    iget-object v3, v0, Lt1;->i:Lv1;

    .line 8
    .line 9
    invoke-virtual {v2, v3}, Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;->get(Ljava/lang/Object;)J

    .line 10
    .line 11
    .line 12
    move-result-wide v4

    .line 13
    const-wide/32 v6, 0x1fffff

    .line 14
    .line 15
    .line 16
    and-long/2addr v4, v6

    .line 17
    long-to-int v2, v4

    .line 18
    const/4 v4, 0x0

    .line 19
    const/4 v5, 0x2

    .line 20
    if-ge v2, v5, :cond_0

    .line 21
    .line 22
    return-object v4

    .line 23
    :cond_0
    invoke-virtual {v0, v2}, Lt1;->d(I)I

    .line 24
    .line 25
    .line 26
    move-result v6

    .line 27
    const/4 v10, 0x0

    .line 28
    const-wide v11, 0x7fffffffffffffffL

    .line 29
    .line 30
    .line 31
    .line 32
    .line 33
    :goto_0
    if-ge v10, v2, :cond_f

    .line 34
    .line 35
    const/4 v15, 0x1

    .line 36
    add-int/2addr v6, v15

    .line 37
    if-le v6, v2, :cond_1

    .line 38
    .line 39
    move v6, v15

    .line 40
    :cond_1
    move/from16 v16, v5

    .line 41
    .line 42
    iget-object v5, v3, Lv1;->h:Lk7;

    .line 43
    .line 44
    invoke-virtual {v5, v6}, Lk7;->b(I)Ljava/lang/Object;

    .line 45
    .line 46
    .line 47
    move-result-object v5

    .line 48
    check-cast v5, Lt1;

    .line 49
    .line 50
    if-eqz v5, :cond_e

    .line 51
    .line 52
    if-eq v5, v0, :cond_e

    .line 53
    .line 54
    iget-object v5, v5, Lt1;->b:Lg9;

    .line 55
    .line 56
    const/4 v7, 0x3

    .line 57
    if-ne v1, v7, :cond_2

    .line 58
    .line 59
    invoke-virtual {v5}, Lg9;->c()Lp8;

    .line 60
    .line 61
    .line 62
    move-result-object v7

    .line 63
    const-wide/16 v25, 0x0

    .line 64
    .line 65
    goto :goto_2

    .line 66
    :cond_2
    invoke-virtual {v5}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 67
    .line 68
    .line 69
    sget-object v7, Li;->a:Lsun/misc/Unsafe;

    .line 70
    .line 71
    sget-wide v8, Lg9;->e:J

    .line 72
    .line 73
    invoke-virtual {v7, v5, v8, v9}, Lsun/misc/Unsafe;->getIntVolatile(Ljava/lang/Object;J)I

    .line 74
    .line 75
    .line 76
    move-result v8

    .line 77
    const-wide/16 v25, 0x0

    .line 78
    .line 79
    sget-wide v13, Lg9;->g:J

    .line 80
    .line 81
    invoke-virtual {v7, v5, v13, v14}, Lsun/misc/Unsafe;->getIntVolatile(Ljava/lang/Object;J)I

    .line 82
    .line 83
    .line 84
    move-result v7

    .line 85
    if-eq v1, v15, :cond_3

    .line 86
    .line 87
    const/4 v15, 0x0

    .line 88
    :cond_3
    :goto_1
    if-eq v8, v7, :cond_6

    .line 89
    .line 90
    if-eqz v15, :cond_4

    .line 91
    .line 92
    sget-object v9, Li;->a:Lsun/misc/Unsafe;

    .line 93
    .line 94
    sget-wide v13, Lg9;->d:J

    .line 95
    .line 96
    invoke-virtual {v9, v5, v13, v14}, Lsun/misc/Unsafe;->getIntVolatile(Ljava/lang/Object;J)I

    .line 97
    .line 98
    .line 99
    move-result v9

    .line 100
    if-eqz v9, :cond_6

    .line 101
    .line 102
    :cond_4
    add-int/lit8 v9, v8, 0x1

    .line 103
    .line 104
    invoke-virtual {v5, v8, v15}, Lg9;->d(IZ)Lp8;

    .line 105
    .line 106
    .line 107
    move-result-object v8

    .line 108
    if-nez v8, :cond_5

    .line 109
    .line 110
    move v8, v9

    .line 111
    goto :goto_1

    .line 112
    :cond_5
    move-object v7, v8

    .line 113
    goto :goto_2

    .line 114
    :cond_6
    move-object v7, v4

    .line 115
    :goto_2
    iget-object v13, v0, Lt1;->c:Lg7;

    .line 116
    .line 117
    if-eqz v7, :cond_7

    .line 118
    .line 119
    iput-object v7, v13, Lg7;->b:Ljava/lang/Object;

    .line 120
    .line 121
    const-wide/16 v14, -0x1

    .line 122
    .line 123
    :goto_3
    const-wide/16 v27, -0x1

    .line 124
    .line 125
    goto :goto_6

    .line 126
    :cond_7
    sget-wide v14, Lg9;->f:J

    .line 127
    .line 128
    :goto_4
    sget-object v7, Li;->a:Lsun/misc/Unsafe;

    .line 129
    .line 130
    invoke-virtual {v7, v5, v14, v15}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 131
    .line 132
    .line 133
    move-result-object v7

    .line 134
    check-cast v7, Lp8;

    .line 135
    .line 136
    if-eqz v7, :cond_8

    .line 137
    .line 138
    and-int v17, v16, v1

    .line 139
    .line 140
    if-nez v17, :cond_9

    .line 141
    .line 142
    :cond_8
    const-wide/16 v14, -0x2

    .line 143
    .line 144
    goto :goto_3

    .line 145
    :cond_9
    sget-object v17, Lr8;->f:Lh1;

    .line 146
    .line 147
    invoke-virtual/range {v17 .. v17}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 148
    .line 149
    .line 150
    invoke-static {}, Ljava/lang/System;->nanoTime()J

    .line 151
    .line 152
    .line 153
    move-result-wide v17

    .line 154
    const-wide/16 v27, -0x1

    .line 155
    .line 156
    iget-wide v8, v7, Lp8;->b:J

    .line 157
    .line 158
    sub-long v17, v17, v8

    .line 159
    .line 160
    sget-wide v8, Lr8;->b:J

    .line 161
    .line 162
    cmp-long v19, v17, v8

    .line 163
    .line 164
    if-gez v19, :cond_a

    .line 165
    .line 166
    sub-long v14, v8, v17

    .line 167
    .line 168
    goto :goto_6

    .line 169
    :cond_a
    :goto_5
    sget-object v17, Li;->a:Lsun/misc/Unsafe;

    .line 170
    .line 171
    sget-wide v19, Lg9;->f:J

    .line 172
    .line 173
    const/16 v22, 0x0

    .line 174
    .line 175
    move-object/from16 v18, v5

    .line 176
    .line 177
    move-object/from16 v21, v7

    .line 178
    .line 179
    invoke-virtual/range {v17 .. v22}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 180
    .line 181
    .line 182
    move-result v5

    .line 183
    move-object/from16 v9, v17

    .line 184
    .line 185
    move-object/from16 v7, v18

    .line 186
    .line 187
    move-object/from16 v8, v21

    .line 188
    .line 189
    if-eqz v5, :cond_c

    .line 190
    .line 191
    iput-object v8, v13, Lg7;->b:Ljava/lang/Object;

    .line 192
    .line 193
    move-wide/from16 v14, v27

    .line 194
    .line 195
    :goto_6
    cmp-long v5, v14, v27

    .line 196
    .line 197
    if-nez v5, :cond_b

    .line 198
    .line 199
    iget-object v0, v13, Lg7;->b:Ljava/lang/Object;

    .line 200
    .line 201
    check-cast v0, Lp8;

    .line 202
    .line 203
    iput-object v4, v13, Lg7;->b:Ljava/lang/Object;

    .line 204
    .line 205
    return-object v0

    .line 206
    :cond_b
    cmp-long v5, v14, v25

    .line 207
    .line 208
    if-lez v5, :cond_e

    .line 209
    .line 210
    invoke-static {v11, v12, v14, v15}, Ljava/lang/Math;->min(JJ)J

    .line 211
    .line 212
    .line 213
    move-result-wide v11

    .line 214
    goto :goto_7

    .line 215
    :cond_c
    invoke-virtual {v9, v7, v14, v15}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 216
    .line 217
    .line 218
    move-result-object v5

    .line 219
    if-eq v5, v8, :cond_d

    .line 220
    .line 221
    move-object v5, v7

    .line 222
    goto :goto_4

    .line 223
    :cond_d
    move-object v5, v7

    .line 224
    move-object v7, v8

    .line 225
    goto :goto_5

    .line 226
    :cond_e
    :goto_7
    add-int/lit8 v10, v10, 0x1

    .line 227
    .line 228
    move/from16 v5, v16

    .line 229
    .line 230
    goto/16 :goto_0

    .line 231
    .line 232
    :cond_f
    const-wide v23, 0x7fffffffffffffffL

    .line 233
    .line 234
    .line 235
    .line 236
    .line 237
    const-wide/16 v25, 0x0

    .line 238
    .line 239
    cmp-long v1, v11, v23

    .line 240
    .line 241
    if-nez v1, :cond_10

    .line 242
    .line 243
    move-wide/from16 v11, v25

    .line 244
    .line 245
    :cond_10
    iput-wide v11, v0, Lt1;->f:J

    .line 246
    .line 247
    return-object v4
.end method

.method public final run()V
    .registers 25

    .line 1
    move-object/from16 v1, p0

    .line 2
    .line 3
    const/4 v6, 0x0

    .line 4
    :goto_0
    move v7, v6

    .line 5
    :cond_0
    :goto_1
    iget-object v0, v1, Lt1;->i:Lv1;

    .line 6
    .line 7
    invoke-virtual {v0}, Lv1;->isTerminated()Z

    .line 8
    .line 9
    .line 10
    move-result v0

    .line 11
    if-nez v0, :cond_c

    .line 12
    .line 13
    iget-object v0, v1, Lt1;->d:Lu1;

    .line 14
    .line 15
    sget-object v2, Lu1;->f:Lu1;

    .line 16
    .line 17
    if-eq v0, v2, :cond_c

    .line 18
    .line 19
    iget-boolean v0, v1, Lt1;->h:Z

    .line 20
    .line 21
    invoke-virtual {v1, v0}, Lt1;->a(Z)Lp8;

    .line 22
    .line 23
    .line 24
    move-result-object v0

    .line 25
    const-wide/16 v8, 0x0

    .line 26
    .line 27
    if-eqz v0, :cond_2

    .line 28
    .line 29
    iput-wide v8, v1, Lt1;->f:J

    .line 30
    .line 31
    iput-wide v8, v1, Lt1;->e:J

    .line 32
    .line 33
    iget-object v2, v1, Lt1;->d:Lu1;

    .line 34
    .line 35
    sget-object v3, Lu1;->d:Lu1;

    .line 36
    .line 37
    if-ne v2, v3, :cond_1

    .line 38
    .line 39
    sget-boolean v2, La3;->a:Z

    .line 40
    .line 41
    sget-object v2, Lu1;->c:Lu1;

    .line 42
    .line 43
    iput-object v2, v1, Lt1;->d:Lu1;

    .line 44
    .line 45
    :cond_1
    :try_start_0
    invoke-interface {v0}, Ljava/lang/Runnable;->run()V
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 46
    .line 47
    .line 48
    goto :goto_0

    .line 49
    :catchall_0
    move-exception v0

    .line 50
    invoke-static {}, Ljava/lang/Thread;->currentThread()Ljava/lang/Thread;

    .line 51
    .line 52
    .line 53
    move-result-object v2

    .line 54
    invoke-virtual {v2}, Ljava/lang/Thread;->getUncaughtExceptionHandler()Ljava/lang/Thread$UncaughtExceptionHandler;

    .line 55
    .line 56
    .line 57
    move-result-object v3

    .line 58
    invoke-interface {v3, v2, v0}, Ljava/lang/Thread$UncaughtExceptionHandler;->uncaughtException(Ljava/lang/Thread;Ljava/lang/Throwable;)V

    .line 59
    .line 60
    .line 61
    goto :goto_0

    .line 62
    :cond_2
    iput-boolean v6, v1, Lt1;->h:Z

    .line 63
    .line 64
    iget-wide v2, v1, Lt1;->f:J

    .line 65
    .line 66
    cmp-long v0, v2, v8

    .line 67
    .line 68
    if-eqz v0, :cond_4

    .line 69
    .line 70
    if-nez v7, :cond_3

    .line 71
    .line 72
    const/4 v0, 0x1

    .line 73
    move v7, v0

    .line 74
    goto :goto_1

    .line 75
    :cond_3
    sget-object v0, Lu1;->d:Lu1;

    .line 76
    .line 77
    invoke-virtual {v1, v0}, Lt1;->h(Lu1;)Z

    .line 78
    .line 79
    .line 80
    invoke-static {}, Ljava/lang/Thread;->interrupted()Z

    .line 81
    .line 82
    .line 83
    iget-wide v2, v1, Lt1;->f:J

    .line 84
    .line 85
    invoke-static {v2, v3}, Ljava/util/concurrent/locks/LockSupport;->parkNanos(J)V

    .line 86
    .line 87
    .line 88
    iput-wide v8, v1, Lt1;->f:J

    .line 89
    .line 90
    goto :goto_0

    .line 91
    :cond_4
    iget-object v0, v1, Lt1;->nextParkedWorker:Ljava/lang/Object;

    .line 92
    .line 93
    sget-object v2, Lv1;->j:Lp2;

    .line 94
    .line 95
    const-wide/32 v10, 0x1fffff

    .line 96
    .line 97
    .line 98
    if-eq v0, v2, :cond_b

    .line 99
    .line 100
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 101
    .line 102
    sget-wide v2, Lt1;->k:J

    .line 103
    .line 104
    const/4 v12, -0x1

    .line 105
    invoke-virtual {v0, v1, v2, v3, v12}, Lsun/misc/Unsafe;->putIntVolatile(Ljava/lang/Object;JI)V

    .line 106
    .line 107
    .line 108
    :goto_2
    iget-object v0, v1, Lt1;->nextParkedWorker:Ljava/lang/Object;

    .line 109
    .line 110
    sget-object v2, Lv1;->j:Lp2;

    .line 111
    .line 112
    if-eq v0, v2, :cond_0

    .line 113
    .line 114
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 115
    .line 116
    sget-wide v2, Lt1;->k:J

    .line 117
    .line 118
    invoke-virtual {v0, v1, v2, v3}, Lsun/misc/Unsafe;->getIntVolatile(Ljava/lang/Object;J)I

    .line 119
    .line 120
    .line 121
    move-result v4

    .line 122
    if-ne v4, v12, :cond_0

    .line 123
    .line 124
    iget-object v4, v1, Lt1;->i:Lv1;

    .line 125
    .line 126
    invoke-virtual {v4}, Lv1;->isTerminated()Z

    .line 127
    .line 128
    .line 129
    move-result v4

    .line 130
    if-nez v4, :cond_0

    .line 131
    .line 132
    iget-object v4, v1, Lt1;->d:Lu1;

    .line 133
    .line 134
    sget-object v13, Lu1;->f:Lu1;

    .line 135
    .line 136
    if-eq v4, v13, :cond_0

    .line 137
    .line 138
    sget-object v4, Lu1;->d:Lu1;

    .line 139
    .line 140
    invoke-virtual {v1, v4}, Lt1;->h(Lu1;)Z

    .line 141
    .line 142
    .line 143
    invoke-static {}, Ljava/lang/Thread;->interrupted()Z

    .line 144
    .line 145
    .line 146
    iget-wide v4, v1, Lt1;->e:J

    .line 147
    .line 148
    cmp-long v4, v4, v8

    .line 149
    .line 150
    if-nez v4, :cond_5

    .line 151
    .line 152
    invoke-static {}, Ljava/lang/System;->nanoTime()J

    .line 153
    .line 154
    .line 155
    move-result-wide v4

    .line 156
    iget-object v14, v1, Lt1;->i:Lv1;

    .line 157
    .line 158
    iget-wide v14, v14, Lv1;->d:J

    .line 159
    .line 160
    add-long/2addr v4, v14

    .line 161
    iput-wide v4, v1, Lt1;->e:J

    .line 162
    .line 163
    :cond_5
    iget-object v4, v1, Lt1;->i:Lv1;

    .line 164
    .line 165
    iget-wide v4, v4, Lv1;->d:J

    .line 166
    .line 167
    invoke-static {v4, v5}, Ljava/util/concurrent/locks/LockSupport;->parkNanos(J)V

    .line 168
    .line 169
    .line 170
    invoke-static {}, Ljava/lang/System;->nanoTime()J

    .line 171
    .line 172
    .line 173
    move-result-wide v4

    .line 174
    iget-wide v14, v1, Lt1;->e:J

    .line 175
    .line 176
    sub-long/2addr v4, v14

    .line 177
    cmp-long v4, v4, v8

    .line 178
    .line 179
    if-ltz v4, :cond_a

    .line 180
    .line 181
    iput-wide v8, v1, Lt1;->e:J

    .line 182
    .line 183
    iget-object v14, v1, Lt1;->i:Lv1;

    .line 184
    .line 185
    iget-object v15, v14, Lv1;->h:Lk7;

    .line 186
    .line 187
    monitor-enter v15

    .line 188
    :try_start_1
    invoke-virtual {v14}, Lv1;->isTerminated()Z

    .line 189
    .line 190
    .line 191
    move-result v4
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_1

    .line 192
    if-eqz v4, :cond_6

    .line 193
    .line 194
    monitor-exit v15

    .line 195
    goto :goto_3

    .line 196
    :cond_6
    :try_start_2
    sget-object v4, Lv1;->i:Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;

    .line 197
    .line 198
    invoke-virtual {v4, v14}, Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;->get(Ljava/lang/Object;)J

    .line 199
    .line 200
    .line 201
    move-result-wide v16

    .line 202
    and-long v8, v16, v10

    .line 203
    .line 204
    long-to-int v5, v8

    .line 205
    iget v8, v14, Lv1;->b:I
    :try_end_2
    .catchall {:try_start_2 .. :try_end_2} :catchall_1

    .line 206
    .line 207
    if-gt v5, v8, :cond_7

    .line 208
    .line 209
    monitor-exit v15

    .line 210
    goto :goto_3

    .line 211
    :cond_7
    move-object v5, v4

    .line 212
    const/4 v4, -0x1

    .line 213
    move-object v8, v5

    .line 214
    const/4 v5, 0x1

    .line 215
    :try_start_3
    invoke-virtual/range {v0 .. v5}, Lsun/misc/Unsafe;->compareAndSwapInt(Ljava/lang/Object;JII)Z

    .line 216
    .line 217
    .line 218
    move-result v0
    :try_end_3
    .catchall {:try_start_3 .. :try_end_3} :catchall_1

    .line 219
    if-nez v0, :cond_8

    .line 220
    .line 221
    monitor-exit v15

    .line 222
    goto :goto_3

    .line 223
    :cond_8
    :try_start_4
    iget v0, v1, Lt1;->indexInArray:I

    .line 224
    .line 225
    invoke-virtual {v1, v6}, Lt1;->f(I)V

    .line 226
    .line 227
    .line 228
    invoke-virtual {v14, v1, v0, v6}, Lv1;->c(Lt1;II)V

    .line 229
    .line 230
    .line 231
    invoke-virtual {v8, v14}, Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;->getAndDecrement(Ljava/lang/Object;)J

    .line 232
    .line 233
    .line 234
    move-result-wide v2

    .line 235
    and-long/2addr v2, v10

    .line 236
    long-to-int v2, v2

    .line 237
    if-eq v2, v0, :cond_9

    .line 238
    .line 239
    iget-object v3, v14, Lv1;->h:Lk7;

    .line 240
    .line 241
    invoke-virtual {v3, v2}, Lk7;->b(I)Ljava/lang/Object;

    .line 242
    .line 243
    .line 244
    move-result-object v3

    .line 245
    invoke-virtual {v3}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 246
    .line 247
    .line 248
    check-cast v3, Lt1;

    .line 249
    .line 250
    iget-object v4, v14, Lv1;->h:Lk7;

    .line 251
    .line 252
    invoke-virtual {v4, v0, v3}, Lk7;->c(ILt1;)V

    .line 253
    .line 254
    .line 255
    invoke-virtual {v3, v0}, Lt1;->f(I)V

    .line 256
    .line 257
    .line 258
    invoke-virtual {v14, v3, v2, v0}, Lv1;->c(Lt1;II)V

    .line 259
    .line 260
    .line 261
    :cond_9
    iget-object v0, v14, Lv1;->h:Lk7;

    .line 262
    .line 263
    const/4 v3, 0x0

    .line 264
    invoke-virtual {v0, v2, v3}, Lk7;->c(ILt1;)V
    :try_end_4
    .catchall {:try_start_4 .. :try_end_4} :catchall_1

    .line 265
    .line 266
    .line 267
    monitor-exit v15

    .line 268
    iput-object v13, v1, Lt1;->d:Lu1;

    .line 269
    .line 270
    goto :goto_3

    .line 271
    :catchall_1
    move-exception v0

    .line 272
    monitor-exit v15

    .line 273
    throw v0

    .line 274
    :cond_a
    :goto_3
    const-wide/16 v8, 0x0

    .line 275
    .line 276
    goto/16 :goto_2

    .line 277
    .line 278
    :cond_b
    iget-object v0, v1, Lt1;->i:Lv1;

    .line 279
    .line 280
    iget-object v3, v1, Lt1;->nextParkedWorker:Ljava/lang/Object;

    .line 281
    .line 282
    if-ne v3, v2, :cond_0

    .line 283
    .line 284
    :goto_4
    sget-object v2, Li;->a:Lsun/misc/Unsafe;

    .line 285
    .line 286
    sget-wide v3, Lv1;->m:J

    .line 287
    .line 288
    invoke-virtual {v2, v0, v3, v4}, Lsun/misc/Unsafe;->getLongVolatile(Ljava/lang/Object;J)J

    .line 289
    .line 290
    .line 291
    move-result-wide v20

    .line 292
    and-long v8, v20, v10

    .line 293
    .line 294
    long-to-int v5, v8

    .line 295
    const-wide/32 v8, 0x200000

    .line 296
    .line 297
    .line 298
    add-long v8, v20, v8

    .line 299
    .line 300
    const-wide/32 v12, -0x200000

    .line 301
    .line 302
    .line 303
    and-long/2addr v8, v12

    .line 304
    iget v12, v1, Lt1;->indexInArray:I

    .line 305
    .line 306
    sget-boolean v13, La3;->a:Z

    .line 307
    .line 308
    iget-object v13, v0, Lv1;->h:Lk7;

    .line 309
    .line 310
    invoke-virtual {v13, v5}, Lk7;->b(I)Ljava/lang/Object;

    .line 311
    .line 312
    .line 313
    move-result-object v5

    .line 314
    iput-object v5, v1, Lt1;->nextParkedWorker:Ljava/lang/Object;

    .line 315
    .line 316
    int-to-long v12, v12

    .line 317
    or-long v22, v8, v12

    .line 318
    .line 319
    move-object/from16 v17, v0

    .line 320
    .line 321
    move-object/from16 v16, v2

    .line 322
    .line 323
    move-wide/from16 v18, v3

    .line 324
    .line 325
    invoke-virtual/range {v16 .. v23}, Lsun/misc/Unsafe;->compareAndSwapLong(Ljava/lang/Object;JJJ)Z

    .line 326
    .line 327
    .line 328
    move-result v0

    .line 329
    if-nez v0, :cond_0

    .line 330
    .line 331
    move-object/from16 v0, v17

    .line 332
    .line 333
    goto :goto_4

    .line 334
    :cond_c
    sget-object v0, Lu1;->f:Lu1;

    .line 335
    .line 336
    invoke-virtual {v1, v0}, Lt1;->h(Lu1;)Z

    .line 337
    .line 338
    .line 339
    return-void
.end method
