.class public Ls;
.super Ljava/lang/Object;
.source "r8-map-id-c36f7910e5e738832dce490d4d50e433989151838492bd7b0a401d8ae62e9110"

# interfaces
.implements Lc0;


# static fields
.field public static final synthetic c:Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;

.field public static final synthetic d:Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;

.field public static final synthetic e:Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;

.field public static final synthetic f:Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;

.field public static final synthetic g:Ljava/util/concurrent/atomic/AtomicReferenceFieldUpdater;

.field public static final synthetic h:J

.field public static final synthetic i:J

.field public static final synthetic j:J

.field public static final synthetic k:J

.field public static final synthetic l:J

.field public static final synthetic m:J

.field public static final synthetic n:J

.field public static final synthetic o:J

.field public static final synthetic p:J


# instance fields
.field private volatile synthetic _closeCause$volatile:Ljava/lang/Object;

.field public final b:I

.field private volatile synthetic bufferEnd$volatile:J

.field private volatile synthetic bufferEndSegment$volatile:Ljava/lang/Object;

.field private volatile synthetic closeHandler$volatile:Ljava/lang/Object;

.field private volatile synthetic completedExpandBuffersAndPauseFlag$volatile:J

.field private volatile synthetic receiveSegment$volatile:Ljava/lang/Object;

.field private volatile synthetic receivers$volatile:J

.field private volatile synthetic sendSegment$volatile:Ljava/lang/Object;

.field private volatile synthetic sendersAndCloseStatus$volatile:J


# direct methods
.method static constructor <clinit>()V
    .registers 5

    .line 1
    const-class v0, Ls;

    .line 2
    .line 3
    const-string v1, "sendersAndCloseStatus$volatile"

    .line 4
    .line 5
    invoke-static {v0, v1}, Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;->newUpdater(Ljava/lang/Class;Ljava/lang/String;)Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;

    .line 6
    .line 7
    .line 8
    move-result-object v2

    .line 9
    sput-object v2, Ls;->c:Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;

    .line 10
    .line 11
    sget-object v2, Li;->a:Lsun/misc/Unsafe;

    .line 12
    .line 13
    invoke-virtual {v0, v1}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;

    .line 14
    .line 15
    .line 16
    move-result-object v1

    .line 17
    invoke-virtual {v2, v1}, Lsun/misc/Unsafe;->objectFieldOffset(Ljava/lang/reflect/Field;)J

    .line 18
    .line 19
    .line 20
    move-result-wide v3

    .line 21
    sput-wide v3, Ls;->p:J

    .line 22
    .line 23
    const-string v1, "receivers$volatile"

    .line 24
    .line 25
    invoke-static {v0, v1}, Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;->newUpdater(Ljava/lang/Class;Ljava/lang/String;)Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;

    .line 26
    .line 27
    .line 28
    move-result-object v3

    .line 29
    sput-object v3, Ls;->d:Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;

    .line 30
    .line 31
    invoke-virtual {v0, v1}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;

    .line 32
    .line 33
    .line 34
    move-result-object v1

    .line 35
    invoke-virtual {v2, v1}, Lsun/misc/Unsafe;->objectFieldOffset(Ljava/lang/reflect/Field;)J

    .line 36
    .line 37
    .line 38
    move-result-wide v3

    .line 39
    sput-wide v3, Ls;->n:J

    .line 40
    .line 41
    const-string v1, "bufferEnd$volatile"

    .line 42
    .line 43
    invoke-static {v0, v1}, Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;->newUpdater(Ljava/lang/Class;Ljava/lang/String;)Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;

    .line 44
    .line 45
    .line 46
    move-result-object v3

    .line 47
    sput-object v3, Ls;->e:Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;

    .line 48
    .line 49
    invoke-virtual {v0, v1}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;

    .line 50
    .line 51
    .line 52
    move-result-object v1

    .line 53
    invoke-virtual {v2, v1}, Lsun/misc/Unsafe;->objectFieldOffset(Ljava/lang/reflect/Field;)J

    .line 54
    .line 55
    .line 56
    move-result-wide v3

    .line 57
    sput-wide v3, Ls;->i:J

    .line 58
    .line 59
    const-string v1, "completedExpandBuffersAndPauseFlag$volatile"

    .line 60
    .line 61
    invoke-static {v0, v1}, Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;->newUpdater(Ljava/lang/Class;Ljava/lang/String;)Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;

    .line 62
    .line 63
    .line 64
    move-result-object v3

    .line 65
    sput-object v3, Ls;->f:Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;

    .line 66
    .line 67
    invoke-virtual {v0, v1}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;

    .line 68
    .line 69
    .line 70
    move-result-object v1

    .line 71
    invoke-virtual {v2, v1}, Lsun/misc/Unsafe;->objectFieldOffset(Ljava/lang/reflect/Field;)J

    .line 72
    .line 73
    .line 74
    move-result-wide v3

    .line 75
    sput-wide v3, Ls;->l:J

    .line 76
    .line 77
    const-string v1, "sendSegment$volatile"

    .line 78
    .line 79
    invoke-virtual {v0, v1}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;

    .line 80
    .line 81
    .line 82
    move-result-object v1

    .line 83
    invoke-virtual {v2, v1}, Lsun/misc/Unsafe;->objectFieldOffset(Ljava/lang/reflect/Field;)J

    .line 84
    .line 85
    .line 86
    move-result-wide v3

    .line 87
    sput-wide v3, Ls;->o:J

    .line 88
    .line 89
    const-class v1, Ljava/lang/Object;

    .line 90
    .line 91
    const-string v3, "receiveSegment$volatile"

    .line 92
    .line 93
    invoke-static {v0, v1, v3}, Ljava/util/concurrent/atomic/AtomicReferenceFieldUpdater;->newUpdater(Ljava/lang/Class;Ljava/lang/Class;Ljava/lang/String;)Ljava/util/concurrent/atomic/AtomicReferenceFieldUpdater;

    .line 94
    .line 95
    .line 96
    move-result-object v1

    .line 97
    sput-object v1, Ls;->g:Ljava/util/concurrent/atomic/AtomicReferenceFieldUpdater;

    .line 98
    .line 99
    invoke-virtual {v0, v3}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;

    .line 100
    .line 101
    .line 102
    move-result-object v1

    .line 103
    invoke-virtual {v2, v1}, Lsun/misc/Unsafe;->objectFieldOffset(Ljava/lang/reflect/Field;)J

    .line 104
    .line 105
    .line 106
    move-result-wide v3

    .line 107
    sput-wide v3, Ls;->m:J

    .line 108
    .line 109
    const-string v1, "bufferEndSegment$volatile"

    .line 110
    .line 111
    invoke-virtual {v0, v1}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;

    .line 112
    .line 113
    .line 114
    move-result-object v1

    .line 115
    invoke-virtual {v2, v1}, Lsun/misc/Unsafe;->objectFieldOffset(Ljava/lang/reflect/Field;)J

    .line 116
    .line 117
    .line 118
    move-result-wide v3

    .line 119
    sput-wide v3, Ls;->j:J

    .line 120
    .line 121
    const-string v1, "_closeCause$volatile"

    .line 122
    .line 123
    invoke-virtual {v0, v1}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;

    .line 124
    .line 125
    .line 126
    move-result-object v1

    .line 127
    invoke-virtual {v2, v1}, Lsun/misc/Unsafe;->objectFieldOffset(Ljava/lang/reflect/Field;)J

    .line 128
    .line 129
    .line 130
    move-result-wide v3

    .line 131
    sput-wide v3, Ls;->h:J

    .line 132
    .line 133
    const-string v1, "closeHandler$volatile"

    .line 134
    .line 135
    invoke-virtual {v0, v1}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;

    .line 136
    .line 137
    .line 138
    move-result-object v0

    .line 139
    invoke-virtual {v2, v0}, Lsun/misc/Unsafe;->objectFieldOffset(Ljava/lang/reflect/Field;)J

    .line 140
    .line 141
    .line 142
    move-result-wide v0

    .line 143
    sput-wide v0, Ls;->k:J

    .line 144
    .line 145
    return-void
.end method

.method public constructor <init>(I)V
    .registers 10

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    iput p1, p0, Ls;->b:I

    .line 5
    .line 6
    if-ltz p1, :cond_3

    .line 7
    .line 8
    sget-object v0, Lu;->a:Lf0;

    .line 9
    .line 10
    if-eqz p1, :cond_1

    .line 11
    .line 12
    const v0, 0x7fffffff

    .line 13
    .line 14
    .line 15
    if-eq p1, v0, :cond_0

    .line 16
    .line 17
    int-to-long v0, p1

    .line 18
    goto :goto_0

    .line 19
    :cond_0
    const-wide v0, 0x7fffffffffffffffL

    .line 20
    .line 21
    .line 22
    .line 23
    .line 24
    goto :goto_0

    .line 25
    :cond_1
    const-wide/16 v0, 0x0

    .line 26
    .line 27
    :goto_0
    iput-wide v0, p0, Ls;->bufferEnd$volatile:J

    .line 28
    .line 29
    invoke-virtual {p0}, Ls;->g()J

    .line 30
    .line 31
    .line 32
    move-result-wide v0

    .line 33
    iput-wide v0, p0, Ls;->completedExpandBuffersAndPauseFlag$volatile:J

    .line 34
    .line 35
    new-instance v2, Lf0;

    .line 36
    .line 37
    const/4 v5, 0x0

    .line 38
    const/4 v7, 0x3

    .line 39
    const-wide/16 v3, 0x0

    .line 40
    .line 41
    move-object v6, p0

    .line 42
    invoke-direct/range {v2 .. v7}, Lf0;-><init>(JLf0;Ls;I)V

    .line 43
    .line 44
    .line 45
    iput-object v2, v6, Ls;->sendSegment$volatile:Ljava/lang/Object;

    .line 46
    .line 47
    iput-object v2, v6, Ls;->receiveSegment$volatile:Ljava/lang/Object;

    .line 48
    .line 49
    invoke-virtual {v6}, Ls;->u()Z

    .line 50
    .line 51
    .line 52
    move-result p0

    .line 53
    if-eqz p0, :cond_2

    .line 54
    .line 55
    sget-object v2, Lu;->a:Lf0;

    .line 56
    .line 57
    invoke-virtual {v2}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 58
    .line 59
    .line 60
    :cond_2
    iput-object v2, v6, Ls;->bufferEndSegment$volatile:Ljava/lang/Object;

    .line 61
    .line 62
    sget-object p0, Lu;->s:Lp2;

    .line 63
    .line 64
    iput-object p0, v6, Ls;->_closeCause$volatile:Ljava/lang/Object;

    .line 65
    .line 66
    return-void

    .line 67
    :cond_3
    const-string p0, "Invalid channel capacity: "

    .line 68
    .line 69
    const-string v0, ", should be >=0"

    .line 70
    .line 71
    invoke-static {p0, p1, v0}, Lq;->b(Ljava/lang/String;ILjava/lang/Object;)V

    .line 72
    .line 73
    .line 74
    const/4 p0, 0x0

    .line 75
    throw p0
.end method

.method public static A(Ljava/lang/Object;)Z
    .registers 4

    .line 1
    instance-of v0, p0, Lz;

    .line 2
    .line 3
    const/4 v1, 0x0

    .line 4
    if-eqz v0, :cond_1

    .line 5
    .line 6
    check-cast p0, Lz;

    .line 7
    .line 8
    sget-object v0, Lu;->a:Lf0;

    .line 9
    .line 10
    const/4 v0, 0x0

    .line 11
    sget-object v2, Lc9;->a:Lc9;

    .line 12
    .line 13
    invoke-virtual {p0, v2, v0}, Lz;->C(Ljava/lang/Object;Lq7;)Lp2;

    .line 14
    .line 15
    .line 16
    move-result-object v0

    .line 17
    if-eqz v0, :cond_0

    .line 18
    .line 19
    sget-boolean v0, La3;->a:Z

    .line 20
    .line 21
    iget v0, p0, Lm3;->c:I

    .line 22
    .line 23
    invoke-virtual {p0, v0}, Lz;->q(I)V

    .line 24
    .line 25
    .line 26
    const/4 p0, 0x1

    .line 27
    return p0

    .line 28
    :cond_0
    return v1

    .line 29
    :cond_1
    const-string v0, "Unexpected waiter: "

    .line 30
    .line 31
    invoke-static {v0, p0}, Lq;->d(Ljava/lang/String;Ljava/lang/Object;)V

    .line 32
    .line 33
    .line 34
    return v1
.end method

.method public static synthetic p(Ls;)V
    .registers 3

    .line 1
    const-wide/16 v0, 0x1

    .line 2
    .line 3
    invoke-virtual {p0, v0, v1}, Ls;->n(J)V

    .line 4
    .line 5
    .line 6
    return-void
.end method


# virtual methods
.method public final B(Lf0;IJLd9;)Ljava/lang/Object;
    .registers 15

    .line 1
    iget-object v0, p1, Lf0;->h:Ljava/util/concurrent/atomic/AtomicReferenceArray;

    .line 2
    .line 3
    invoke-virtual {p1, p2}, Lf0;->l(I)Ljava/lang/Object;

    .line 4
    .line 5
    .line 6
    move-result-object v1

    .line 7
    const/4 v2, 0x0

    .line 8
    const-wide v3, 0xfffffffffffffffL

    .line 9
    .line 10
    .line 11
    .line 12
    .line 13
    sget-wide v5, Ls;->p:J

    .line 14
    .line 15
    if-nez v1, :cond_1

    .line 16
    .line 17
    sget-object v7, Li;->a:Lsun/misc/Unsafe;

    .line 18
    .line 19
    invoke-virtual {v7, p0, v5, v6}, Lsun/misc/Unsafe;->getLongVolatile(Ljava/lang/Object;J)J

    .line 20
    .line 21
    .line 22
    move-result-wide v7

    .line 23
    and-long/2addr v7, v3

    .line 24
    cmp-long v7, p3, v7

    .line 25
    .line 26
    if-ltz v7, :cond_2

    .line 27
    .line 28
    if-nez p5, :cond_0

    .line 29
    .line 30
    sget-object p0, Lu;->n:Lp2;

    .line 31
    .line 32
    return-object p0

    .line 33
    :cond_0
    invoke-virtual {p1, p2, v1, p5}, Lf0;->k(ILjava/lang/Object;Ljava/lang/Object;)Z

    .line 34
    .line 35
    .line 36
    move-result v1

    .line 37
    if-eqz v1, :cond_2

    .line 38
    .line 39
    invoke-virtual {p0}, Ls;->d()V

    .line 40
    .line 41
    .line 42
    sget-object p0, Lu;->m:Lp2;

    .line 43
    .line 44
    return-object p0

    .line 45
    :cond_1
    sget-object v7, Lu;->d:Lp2;

    .line 46
    .line 47
    if-ne v1, v7, :cond_2

    .line 48
    .line 49
    sget-object v7, Lu;->i:Lp2;

    .line 50
    .line 51
    invoke-virtual {p1, p2, v1, v7}, Lf0;->k(ILjava/lang/Object;Ljava/lang/Object;)Z

    .line 52
    .line 53
    .line 54
    move-result v1

    .line 55
    if-eqz v1, :cond_2

    .line 56
    .line 57
    invoke-virtual {p0}, Ls;->d()V

    .line 58
    .line 59
    .line 60
    shl-int/lit8 p0, p2, 0x1

    .line 61
    .line 62
    invoke-virtual {v0, p0}, Ljava/util/concurrent/atomic/AtomicReferenceArray;->get(I)Ljava/lang/Object;

    .line 63
    .line 64
    .line 65
    move-result-object p0

    .line 66
    invoke-virtual {p1, p2, v2}, Lf0;->n(ILjava/lang/Object;)V

    .line 67
    .line 68
    .line 69
    return-object p0

    .line 70
    :cond_2
    invoke-virtual {p1, p2}, Lf0;->l(I)Ljava/lang/Object;

    .line 71
    .line 72
    .line 73
    move-result-object v1

    .line 74
    if-eqz v1, :cond_a

    .line 75
    .line 76
    sget-object v7, Lu;->e:Lp2;

    .line 77
    .line 78
    if-eq v1, v7, :cond_a

    .line 79
    .line 80
    sget-object v7, Lu;->d:Lp2;

    .line 81
    .line 82
    if-ne v1, v7, :cond_3

    .line 83
    .line 84
    sget-object v7, Lu;->i:Lp2;

    .line 85
    .line 86
    invoke-virtual {p1, p2, v1, v7}, Lf0;->k(ILjava/lang/Object;Ljava/lang/Object;)Z

    .line 87
    .line 88
    .line 89
    move-result v1

    .line 90
    if-eqz v1, :cond_2

    .line 91
    .line 92
    invoke-virtual {p0}, Ls;->d()V

    .line 93
    .line 94
    .line 95
    shl-int/lit8 p0, p2, 0x1

    .line 96
    .line 97
    invoke-virtual {v0, p0}, Ljava/util/concurrent/atomic/AtomicReferenceArray;->get(I)Ljava/lang/Object;

    .line 98
    .line 99
    .line 100
    move-result-object p0

    .line 101
    invoke-virtual {p1, p2, v2}, Lf0;->n(ILjava/lang/Object;)V

    .line 102
    .line 103
    .line 104
    return-object p0

    .line 105
    :cond_3
    sget-object v7, Lu;->j:Lp2;

    .line 106
    .line 107
    if-ne v1, v7, :cond_4

    .line 108
    .line 109
    sget-object p0, Lu;->o:Lp2;

    .line 110
    .line 111
    return-object p0

    .line 112
    :cond_4
    sget-object v8, Lu;->h:Lp2;

    .line 113
    .line 114
    if-ne v1, v8, :cond_5

    .line 115
    .line 116
    sget-object p0, Lu;->o:Lp2;

    .line 117
    .line 118
    return-object p0

    .line 119
    :cond_5
    sget-object v8, Lu;->l:Lp2;

    .line 120
    .line 121
    if-ne v1, v8, :cond_6

    .line 122
    .line 123
    invoke-virtual {p0}, Ls;->d()V

    .line 124
    .line 125
    .line 126
    sget-object p0, Lu;->o:Lp2;

    .line 127
    .line 128
    return-object p0

    .line 129
    :cond_6
    sget-object v8, Lu;->g:Lp2;

    .line 130
    .line 131
    if-eq v1, v8, :cond_2

    .line 132
    .line 133
    sget-object v8, Lu;->f:Lp2;

    .line 134
    .line 135
    invoke-virtual {p1, p2, v1, v8}, Lf0;->k(ILjava/lang/Object;Ljava/lang/Object;)Z

    .line 136
    .line 137
    .line 138
    move-result v8

    .line 139
    if-eqz v8, :cond_2

    .line 140
    .line 141
    instance-of p3, v1, Le9;

    .line 142
    .line 143
    if-eqz p3, :cond_7

    .line 144
    .line 145
    check-cast v1, Le9;

    .line 146
    .line 147
    iget-object v1, v1, Le9;->a:Ld9;

    .line 148
    .line 149
    :cond_7
    invoke-static {v1}, Ls;->A(Ljava/lang/Object;)Z

    .line 150
    .line 151
    .line 152
    move-result p4

    .line 153
    if-eqz p4, :cond_8

    .line 154
    .line 155
    sget-object p3, Lu;->i:Lp2;

    .line 156
    .line 157
    invoke-virtual {p1, p2, p3}, Lf0;->o(ILp2;)V

    .line 158
    .line 159
    .line 160
    invoke-virtual {p0}, Ls;->d()V

    .line 161
    .line 162
    .line 163
    shl-int/lit8 p0, p2, 0x1

    .line 164
    .line 165
    invoke-virtual {v0, p0}, Ljava/util/concurrent/atomic/AtomicReferenceArray;->get(I)Ljava/lang/Object;

    .line 166
    .line 167
    .line 168
    move-result-object p0

    .line 169
    invoke-virtual {p1, p2, v2}, Lf0;->n(ILjava/lang/Object;)V

    .line 170
    .line 171
    .line 172
    return-object p0

    .line 173
    :cond_8
    invoke-virtual {p1, p2, v7}, Lf0;->o(ILp2;)V

    .line 174
    .line 175
    .line 176
    invoke-virtual {p1}, Lu7;->i()V

    .line 177
    .line 178
    .line 179
    if-eqz p3, :cond_9

    .line 180
    .line 181
    invoke-virtual {p0}, Ls;->d()V

    .line 182
    .line 183
    .line 184
    :cond_9
    sget-object p0, Lu;->o:Lp2;

    .line 185
    .line 186
    return-object p0

    .line 187
    :cond_a
    sget-object v7, Li;->a:Lsun/misc/Unsafe;

    .line 188
    .line 189
    invoke-virtual {v7, p0, v5, v6}, Lsun/misc/Unsafe;->getLongVolatile(Ljava/lang/Object;J)J

    .line 190
    .line 191
    .line 192
    move-result-wide v7

    .line 193
    and-long/2addr v7, v3

    .line 194
    cmp-long v7, p3, v7

    .line 195
    .line 196
    if-gez v7, :cond_b

    .line 197
    .line 198
    sget-object v7, Lu;->h:Lp2;

    .line 199
    .line 200
    invoke-virtual {p1, p2, v1, v7}, Lf0;->k(ILjava/lang/Object;Ljava/lang/Object;)Z

    .line 201
    .line 202
    .line 203
    move-result v1

    .line 204
    if-eqz v1, :cond_2

    .line 205
    .line 206
    invoke-virtual {p0}, Ls;->d()V

    .line 207
    .line 208
    .line 209
    sget-object p0, Lu;->o:Lp2;

    .line 210
    .line 211
    return-object p0

    .line 212
    :cond_b
    if-nez p5, :cond_c

    .line 213
    .line 214
    sget-object p0, Lu;->n:Lp2;

    .line 215
    .line 216
    return-object p0

    .line 217
    :cond_c
    invoke-virtual {p1, p2, v1, p5}, Lf0;->k(ILjava/lang/Object;Ljava/lang/Object;)Z

    .line 218
    .line 219
    .line 220
    move-result v1

    .line 221
    if-eqz v1, :cond_2

    .line 222
    .line 223
    invoke-virtual {p0}, Ls;->d()V

    .line 224
    .line 225
    .line 226
    sget-object p0, Lu;->m:Lp2;

    .line 227
    .line 228
    return-object p0
.end method

.method public final C(Lf0;ILjava/lang/Object;JLjava/lang/Object;Z)I
    .registers 12

    .line 1
    invoke-virtual {p1, p2, p3}, Lf0;->n(ILjava/lang/Object;)V

    if-eqz p7, :cond_0

    .line 2
    invoke-virtual/range {p0 .. p7}, Ls;->D(Lf0;ILjava/lang/Object;JLjava/lang/Object;Z)I

    move-result p0

    return p0

    .line 3
    :cond_0
    invoke-virtual {p1, p2}, Lf0;->l(I)Ljava/lang/Object;

    move-result-object v0

    const/4 v1, 0x1

    const/4 v2, 0x0

    if-nez v0, :cond_3

    .line 4
    invoke-virtual {p0, p4, p5}, Ls;->a(J)Z

    move-result v0

    if-eqz v0, :cond_1

    .line 5
    sget-object v0, Lu;->d:Lp2;

    invoke-virtual {p1, p2, v2, v0}, Lf0;->k(ILjava/lang/Object;Ljava/lang/Object;)Z

    move-result v0

    if-eqz v0, :cond_6

    return v1

    :cond_1
    if-nez p6, :cond_2

    const/4 p0, 0x3

    return p0

    .line 6
    :cond_2
    invoke-virtual {p1, p2, v2, p6}, Lf0;->k(ILjava/lang/Object;Ljava/lang/Object;)Z

    move-result v0

    if-eqz v0, :cond_6

    const/4 p0, 0x2

    return p0

    .line 7
    :cond_3
    instance-of v3, v0, Ld9;

    if-eqz v3, :cond_6

    .line 8
    invoke-virtual {p1, p2, v2}, Lf0;->n(ILjava/lang/Object;)V

    .line 9
    invoke-virtual {p0, v0, p3}, Ls;->z(Ljava/lang/Object;Ljava/lang/Object;)Z

    move-result p0

    if-eqz p0, :cond_4

    .line 10
    sget-object p0, Lu;->i:Lp2;

    .line 11
    invoke-virtual {p1, p2, p0}, Lf0;->o(ILp2;)V

    const/4 p0, 0x0

    return p0

    .line 12
    :cond_4
    sget-object p0, Lu;->k:Lp2;

    .line 13
    iget-object p3, p1, Lf0;->h:Ljava/util/concurrent/atomic/AtomicReferenceArray;

    shl-int/lit8 p4, p2, 0x1

    add-int/2addr p4, v1

    .line 14
    invoke-virtual {p3, p4, p0}, Ljava/util/concurrent/atomic/AtomicReferenceArray;->getAndSet(ILjava/lang/Object;)Ljava/lang/Object;

    move-result-object p3

    if-eq p3, p0, :cond_5

    .line 15
    invoke-virtual {p1, p2, v1}, Lf0;->m(IZ)V

    :cond_5
    const/4 p0, 0x5

    return p0

    .line 16
    :cond_6
    invoke-virtual/range {p0 .. p7}, Ls;->D(Lf0;ILjava/lang/Object;JLjava/lang/Object;Z)I

    move-result p0

    return p0
.end method

.method public final D(Lf0;ILjava/lang/Object;JLjava/lang/Object;Z)I
    .registers 13

    .line 1
    :cond_0
    invoke-virtual {p1, p2}, Lf0;->l(I)Ljava/lang/Object;

    move-result-object v0

    const/4 v1, 0x4

    const/4 v2, 0x1

    const/4 v3, 0x0

    if-nez v0, :cond_4

    .line 2
    invoke-virtual {p0, p4, p5}, Ls;->a(J)Z

    move-result v0

    if-eqz v0, :cond_1

    if-nez p7, :cond_1

    .line 3
    sget-object v0, Lu;->d:Lp2;

    invoke-virtual {p1, p2, v3, v0}, Lf0;->k(ILjava/lang/Object;Ljava/lang/Object;)Z

    move-result v0

    if-eqz v0, :cond_0

    goto :goto_0

    :cond_1
    if-eqz p7, :cond_2

    .line 4
    sget-object v0, Lu;->j:Lp2;

    .line 5
    invoke-virtual {p1, p2, v3, v0}, Lf0;->k(ILjava/lang/Object;Ljava/lang/Object;)Z

    move-result v0

    if-eqz v0, :cond_0

    .line 6
    invoke-virtual {p1}, Lu7;->i()V

    return v1

    :cond_2
    if-nez p6, :cond_3

    const/4 p0, 0x3

    return p0

    .line 7
    :cond_3
    invoke-virtual {p1, p2, v3, p6}, Lf0;->k(ILjava/lang/Object;Ljava/lang/Object;)Z

    move-result v0

    if-eqz v0, :cond_0

    const/4 p0, 0x2

    return p0

    .line 8
    :cond_4
    sget-object v4, Lu;->e:Lp2;

    if-ne v0, v4, :cond_5

    .line 9
    sget-object v1, Lu;->d:Lp2;

    invoke-virtual {p1, p2, v0, v1}, Lf0;->k(ILjava/lang/Object;Ljava/lang/Object;)Z

    move-result v0

    if-eqz v0, :cond_0

    :goto_0
    return v2

    .line 10
    :cond_5
    sget-object p4, Lu;->k:Lp2;

    const/4 p5, 0x5

    if-ne v0, p4, :cond_6

    .line 11
    invoke-virtual {p1, p2, v3}, Lf0;->n(ILjava/lang/Object;)V

    return p5

    .line 12
    :cond_6
    sget-object p6, Lu;->h:Lp2;

    if-ne v0, p6, :cond_7

    .line 13
    invoke-virtual {p1, p2, v3}, Lf0;->n(ILjava/lang/Object;)V

    return p5

    .line 14
    :cond_7
    sget-object p6, Lu;->l:Lp2;

    if-ne v0, p6, :cond_8

    .line 15
    invoke-virtual {p1, p2, v3}, Lf0;->n(ILjava/lang/Object;)V

    .line 16
    invoke-virtual {p0}, Ls;->s()V

    return v1

    .line 17
    :cond_8
    sget-boolean p6, La3;->a:Z

    .line 18
    invoke-virtual {p1, p2, v3}, Lf0;->n(ILjava/lang/Object;)V

    .line 19
    instance-of p6, v0, Le9;

    if-eqz p6, :cond_9

    check-cast v0, Le9;

    iget-object v0, v0, Le9;->a:Ld9;

    .line 20
    :cond_9
    invoke-virtual {p0, v0, p3}, Ls;->z(Ljava/lang/Object;Ljava/lang/Object;)Z

    move-result p0

    if-eqz p0, :cond_a

    .line 21
    sget-object p0, Lu;->i:Lp2;

    .line 22
    invoke-virtual {p1, p2, p0}, Lf0;->o(ILp2;)V

    const/4 p0, 0x0

    return p0

    .line 23
    :cond_a
    iget-object p0, p1, Lf0;->h:Ljava/util/concurrent/atomic/AtomicReferenceArray;

    shl-int/lit8 p3, p2, 0x1

    add-int/2addr p3, v2

    .line 24
    invoke-virtual {p0, p3, p4}, Ljava/util/concurrent/atomic/AtomicReferenceArray;->getAndSet(ILjava/lang/Object;)Ljava/lang/Object;

    move-result-object p0

    if-eq p0, p4, :cond_b

    .line 25
    invoke-virtual {p1, p2, v2}, Lf0;->m(IZ)V

    :cond_b
    return p5
.end method

.method public final a(J)Z
    .registers 7

    .line 1
    invoke-virtual {p0}, Ls;->g()J

    .line 2
    .line 3
    .line 4
    move-result-wide v0

    .line 5
    cmp-long v0, p1, v0

    .line 6
    .line 7
    if-ltz v0, :cond_0

    .line 8
    .line 9
    invoke-virtual {p0}, Ls;->k()J

    .line 10
    .line 11
    .line 12
    move-result-wide v0

    .line 13
    iget p0, p0, Ls;->b:I

    .line 14
    .line 15
    int-to-long v2, p0

    .line 16
    add-long/2addr v0, v2

    .line 17
    cmp-long p0, p1, v0

    .line 18
    .line 19
    if-ltz p0, :cond_0

    .line 20
    .line 21
    const/4 p0, 0x0

    .line 22
    return p0

    .line 23
    :cond_0
    const/4 p0, 0x1

    .line 24
    return p0
.end method

.method public final b(J)Lf0;
    .registers 14

    .line 1
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 2
    .line 3
    sget-wide v1, Ls;->j:J

    .line 4
    .line 5
    invoke-virtual {v0, p0, v1, v2}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 6
    .line 7
    .line 8
    move-result-object v1

    .line 9
    sget-wide v2, Ls;->o:J

    .line 10
    .line 11
    invoke-virtual {v0, p0, v2, v3}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 12
    .line 13
    .line 14
    move-result-object v2

    .line 15
    check-cast v2, Lf0;

    .line 16
    .line 17
    iget-wide v3, v2, Lu7;->d:J

    .line 18
    .line 19
    move-object v5, v1

    .line 20
    check-cast v5, Lf0;

    .line 21
    .line 22
    iget-wide v5, v5, Lu7;->d:J

    .line 23
    .line 24
    cmp-long v3, v3, v5

    .line 25
    .line 26
    if-lez v3, :cond_0

    .line 27
    .line 28
    move-object v1, v2

    .line 29
    :cond_0
    sget-wide v2, Ls;->m:J

    .line 30
    .line 31
    invoke-virtual {v0, p0, v2, v3}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 32
    .line 33
    .line 34
    move-result-object v0

    .line 35
    check-cast v0, Lf0;

    .line 36
    .line 37
    iget-wide v2, v0, Lu7;->d:J

    .line 38
    .line 39
    move-object v4, v1

    .line 40
    check-cast v4, Lf0;

    .line 41
    .line 42
    iget-wide v4, v4, Lu7;->d:J

    .line 43
    .line 44
    cmp-long v2, v2, v4

    .line 45
    .line 46
    if-lez v2, :cond_1

    .line 47
    .line 48
    move-object v1, v0

    .line 49
    :cond_1
    check-cast v1, Lc1;

    .line 50
    .line 51
    :cond_2
    move-object v3, v1

    .line 52
    :goto_0
    sget v0, Lc1;->c:I

    .line 53
    .line 54
    invoke-virtual {v3}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 55
    .line 56
    .line 57
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 58
    .line 59
    sget-wide v1, Lc1;->a:J

    .line 60
    .line 61
    invoke-virtual {v0, v3, v1, v2}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 62
    .line 63
    .line 64
    move-result-object v0

    .line 65
    sget-object v7, Ly7;->a:Lp2;

    .line 66
    .line 67
    if-eq v0, v7, :cond_4

    .line 68
    .line 69
    move-object v1, v0

    .line 70
    check-cast v1, Lc1;

    .line 71
    .line 72
    if-nez v1, :cond_2

    .line 73
    .line 74
    :cond_3
    sget-object v2, Li;->a:Lsun/misc/Unsafe;

    .line 75
    .line 76
    sget-wide v4, Lc1;->a:J

    .line 77
    .line 78
    const/4 v6, 0x0

    .line 79
    invoke-virtual/range {v2 .. v7}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 80
    .line 81
    .line 82
    move-result v0

    .line 83
    if-eqz v0, :cond_14

    .line 84
    .line 85
    :cond_4
    check-cast v3, Lf0;

    .line 86
    .line 87
    invoke-virtual {p0}, Ls;->t()Z

    .line 88
    .line 89
    .line 90
    move-result v0

    .line 91
    const/4 v1, 0x1

    .line 92
    const/4 v2, -0x1

    .line 93
    if-eqz v0, :cond_b

    .line 94
    .line 95
    move-object v0, v3

    .line 96
    :cond_5
    sget v4, Lu;->b:I

    .line 97
    .line 98
    sub-int/2addr v4, v1

    .line 99
    :goto_1
    const-wide/16 v5, -0x1

    .line 100
    .line 101
    if-ge v2, v4, :cond_9

    .line 102
    .line 103
    iget-wide v7, v0, Lu7;->d:J

    .line 104
    .line 105
    sget v9, Lu;->b:I

    .line 106
    .line 107
    int-to-long v9, v9

    .line 108
    mul-long/2addr v7, v9

    .line 109
    int-to-long v9, v4

    .line 110
    add-long/2addr v7, v9

    .line 111
    invoke-virtual {p0}, Ls;->k()J

    .line 112
    .line 113
    .line 114
    move-result-wide v9

    .line 115
    cmp-long v9, v7, v9

    .line 116
    .line 117
    if-ltz v9, :cond_a

    .line 118
    .line 119
    :cond_6
    invoke-virtual {v0, v4}, Lf0;->l(I)Ljava/lang/Object;

    .line 120
    .line 121
    .line 122
    move-result-object v9

    .line 123
    if-eqz v9, :cond_7

    .line 124
    .line 125
    sget-object v10, Lu;->e:Lp2;

    .line 126
    .line 127
    if-eq v9, v10, :cond_7

    .line 128
    .line 129
    sget-object v10, Lu;->d:Lp2;

    .line 130
    .line 131
    if-ne v9, v10, :cond_8

    .line 132
    .line 133
    goto :goto_2

    .line 134
    :cond_7
    sget-object v10, Lu;->l:Lp2;

    .line 135
    .line 136
    invoke-virtual {v0, v4, v9, v10}, Lf0;->k(ILjava/lang/Object;Ljava/lang/Object;)Z

    .line 137
    .line 138
    .line 139
    move-result v9

    .line 140
    if-eqz v9, :cond_6

    .line 141
    .line 142
    invoke-virtual {v0}, Lu7;->i()V

    .line 143
    .line 144
    .line 145
    :cond_8
    add-int/lit8 v4, v4, -0x1

    .line 146
    .line 147
    goto :goto_1

    .line 148
    :cond_9
    sget-object v4, Li;->a:Lsun/misc/Unsafe;

    .line 149
    .line 150
    sget-wide v7, Lc1;->b:J

    .line 151
    .line 152
    invoke-virtual {v4, v0, v7, v8}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 153
    .line 154
    .line 155
    move-result-object v0

    .line 156
    check-cast v0, Lc1;

    .line 157
    .line 158
    check-cast v0, Lf0;

    .line 159
    .line 160
    if-nez v0, :cond_5

    .line 161
    .line 162
    :cond_a
    move-wide v7, v5

    .line 163
    :goto_2
    cmp-long v0, v7, v5

    .line 164
    .line 165
    if-eqz v0, :cond_b

    .line 166
    .line 167
    invoke-virtual {p0, v7, v8}, Ls;->c(J)V

    .line 168
    .line 169
    .line 170
    :cond_b
    const/4 v0, 0x0

    .line 171
    move-object v4, v3

    .line 172
    :goto_3
    if-eqz v4, :cond_11

    .line 173
    .line 174
    sget v5, Lu;->b:I

    .line 175
    .line 176
    sub-int/2addr v5, v1

    .line 177
    :goto_4
    if-ge v2, v5, :cond_10

    .line 178
    .line 179
    iget-wide v6, v4, Lu7;->d:J

    .line 180
    .line 181
    sget v8, Lu;->b:I

    .line 182
    .line 183
    int-to-long v8, v8

    .line 184
    mul-long/2addr v6, v8

    .line 185
    int-to-long v8, v5

    .line 186
    add-long/2addr v6, v8

    .line 187
    cmp-long v6, v6, p1

    .line 188
    .line 189
    if-ltz v6, :cond_11

    .line 190
    .line 191
    :cond_c
    invoke-virtual {v4, v5}, Lf0;->l(I)Ljava/lang/Object;

    .line 192
    .line 193
    .line 194
    move-result-object v6

    .line 195
    if-eqz v6, :cond_e

    .line 196
    .line 197
    sget-object v7, Lu;->e:Lp2;

    .line 198
    .line 199
    if-eq v6, v7, :cond_e

    .line 200
    .line 201
    instance-of v7, v6, Le9;

    .line 202
    .line 203
    if-eqz v7, :cond_d

    .line 204
    .line 205
    sget-object v7, Lu;->l:Lp2;

    .line 206
    .line 207
    invoke-virtual {v4, v5, v6, v7}, Lf0;->k(ILjava/lang/Object;Ljava/lang/Object;)Z

    .line 208
    .line 209
    .line 210
    move-result v7

    .line 211
    if-eqz v7, :cond_c

    .line 212
    .line 213
    check-cast v6, Le9;

    .line 214
    .line 215
    iget-object v6, v6, Le9;->a:Ld9;

    .line 216
    .line 217
    invoke-static {v0, v6}, Lw5;->k(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;

    .line 218
    .line 219
    .line 220
    move-result-object v0

    .line 221
    invoke-virtual {v4, v5, v1}, Lf0;->m(IZ)V

    .line 222
    .line 223
    .line 224
    goto :goto_5

    .line 225
    :cond_d
    instance-of v7, v6, Ld9;

    .line 226
    .line 227
    if-eqz v7, :cond_f

    .line 228
    .line 229
    sget-object v7, Lu;->l:Lp2;

    .line 230
    .line 231
    invoke-virtual {v4, v5, v6, v7}, Lf0;->k(ILjava/lang/Object;Ljava/lang/Object;)Z

    .line 232
    .line 233
    .line 234
    move-result v7

    .line 235
    if-eqz v7, :cond_c

    .line 236
    .line 237
    invoke-static {v0, v6}, Lw5;->k(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;

    .line 238
    .line 239
    .line 240
    move-result-object v0

    .line 241
    invoke-virtual {v4, v5, v1}, Lf0;->m(IZ)V

    .line 242
    .line 243
    .line 244
    goto :goto_5

    .line 245
    :cond_e
    sget-object v7, Lu;->l:Lp2;

    .line 246
    .line 247
    invoke-virtual {v4, v5, v6, v7}, Lf0;->k(ILjava/lang/Object;Ljava/lang/Object;)Z

    .line 248
    .line 249
    .line 250
    move-result v6

    .line 251
    if-eqz v6, :cond_c

    .line 252
    .line 253
    invoke-virtual {v4}, Lu7;->i()V

    .line 254
    .line 255
    .line 256
    :cond_f
    :goto_5
    add-int/lit8 v5, v5, -0x1

    .line 257
    .line 258
    goto :goto_4

    .line 259
    :cond_10
    sget-object v5, Li;->a:Lsun/misc/Unsafe;

    .line 260
    .line 261
    sget-wide v6, Lc1;->b:J

    .line 262
    .line 263
    invoke-virtual {v5, v4, v6, v7}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 264
    .line 265
    .line 266
    move-result-object v4

    .line 267
    check-cast v4, Lc1;

    .line 268
    .line 269
    check-cast v4, Lf0;

    .line 270
    .line 271
    goto :goto_3

    .line 272
    :cond_11
    if-eqz v0, :cond_13

    .line 273
    .line 274
    instance-of p1, v0, Ljava/util/ArrayList;

    .line 275
    .line 276
    if-nez p1, :cond_12

    .line 277
    .line 278
    check-cast v0, Ld9;

    .line 279
    .line 280
    invoke-virtual {p0, v0, v1}, Ls;->y(Ld9;Z)V

    .line 281
    .line 282
    .line 283
    return-object v3

    .line 284
    :cond_12
    check-cast v0, Ljava/util/ArrayList;

    .line 285
    .line 286
    invoke-virtual {v0}, Ljava/util/ArrayList;->size()I

    .line 287
    .line 288
    .line 289
    move-result p1

    .line 290
    sub-int/2addr p1, v1

    .line 291
    :goto_6
    if-ge v2, p1, :cond_13

    .line 292
    .line 293
    invoke-virtual {v0, p1}, Ljava/util/ArrayList;->get(I)Ljava/lang/Object;

    .line 294
    .line 295
    .line 296
    move-result-object p2

    .line 297
    check-cast p2, Ld9;

    .line 298
    .line 299
    invoke-virtual {p0, p2, v1}, Ls;->y(Ld9;Z)V

    .line 300
    .line 301
    .line 302
    add-int/lit8 p1, p1, -0x1

    .line 303
    .line 304
    goto :goto_6

    .line 305
    :cond_13
    return-object v3

    .line 306
    :cond_14
    invoke-virtual {v2, v3, v4, v5}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 307
    .line 308
    .line 309
    move-result-object v0

    .line 310
    if-eqz v0, :cond_3

    .line 311
    .line 312
    goto/16 :goto_0
.end method

.method public final c(J)V
    .registers 14

    .line 1
    sget-boolean v0, La3;->a:Z

    .line 2
    .line 3
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 4
    .line 5
    sget-wide v1, Ls;->m:J

    .line 6
    .line 7
    invoke-virtual {v0, p0, v1, v2}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 8
    .line 9
    .line 10
    move-result-object v0

    .line 11
    check-cast v0, Lf0;

    .line 12
    .line 13
    :goto_0
    sget-object v1, Li;->a:Lsun/misc/Unsafe;

    .line 14
    .line 15
    sget-wide v3, Ls;->n:J

    .line 16
    .line 17
    invoke-virtual {v1, p0, v3, v4}, Lsun/misc/Unsafe;->getLongVolatile(Ljava/lang/Object;J)J

    .line 18
    .line 19
    .line 20
    move-result-wide v5

    .line 21
    iget v2, p0, Ls;->b:I

    .line 22
    .line 23
    int-to-long v7, v2

    .line 24
    add-long/2addr v7, v5

    .line 25
    invoke-virtual {p0}, Ls;->g()J

    .line 26
    .line 27
    .line 28
    move-result-wide v9

    .line 29
    invoke-static {v7, v8, v9, v10}, Ljava/lang/Math;->max(JJ)J

    .line 30
    .line 31
    .line 32
    move-result-wide v7

    .line 33
    cmp-long v2, p1, v7

    .line 34
    .line 35
    if-gez v2, :cond_0

    .line 36
    .line 37
    return-void

    .line 38
    :cond_0
    const-wide/16 v7, 0x1

    .line 39
    .line 40
    add-long/2addr v7, v5

    .line 41
    move-object v2, p0

    .line 42
    invoke-virtual/range {v1 .. v8}, Lsun/misc/Unsafe;->compareAndSwapLong(Ljava/lang/Object;JJJ)Z

    .line 43
    .line 44
    .line 45
    move-result p0

    .line 46
    if-eqz p0, :cond_4

    .line 47
    .line 48
    sget p0, Lu;->b:I

    .line 49
    .line 50
    int-to-long v3, p0

    .line 51
    div-long v7, v5, v3

    .line 52
    .line 53
    rem-long v3, v5, v3

    .line 54
    .line 55
    long-to-int p0, v3

    .line 56
    iget-wide v3, v0, Lu7;->d:J

    .line 57
    .line 58
    cmp-long v1, v3, v7

    .line 59
    .line 60
    if-eqz v1, :cond_1

    .line 61
    .line 62
    invoke-virtual {v2, v7, v8, v0}, Ls;->e(JLf0;)Lf0;

    .line 63
    .line 64
    .line 65
    move-result-object v1

    .line 66
    if-eqz v1, :cond_4

    .line 67
    .line 68
    move-object v0, v1

    .line 69
    :cond_1
    const/4 v10, 0x0

    .line 70
    move v7, p0

    .line 71
    move-wide v8, v5

    .line 72
    move-object v6, v0

    .line 73
    move-object v5, v2

    .line 74
    invoke-virtual/range {v5 .. v10}, Ls;->B(Lf0;IJLd9;)Ljava/lang/Object;

    .line 75
    .line 76
    .line 77
    move-result-object p0

    .line 78
    sget-object v0, Lu;->o:Lp2;

    .line 79
    .line 80
    if-ne p0, v0, :cond_2

    .line 81
    .line 82
    invoke-virtual {v2}, Ls;->m()J

    .line 83
    .line 84
    .line 85
    move-result-wide v0

    .line 86
    cmp-long p0, v8, v0

    .line 87
    .line 88
    if-gez p0, :cond_3

    .line 89
    .line 90
    invoke-virtual {v6}, Lc1;->b()V

    .line 91
    .line 92
    .line 93
    goto :goto_1

    .line 94
    :cond_2
    invoke-virtual {v6}, Lc1;->b()V

    .line 95
    .line 96
    .line 97
    :cond_3
    :goto_1
    move-object p0, v2

    .line 98
    move-object v0, v6

    .line 99
    goto :goto_0

    .line 100
    :cond_4
    move-object p0, v2

    .line 101
    goto :goto_0
.end method

.method public final d()V
    .registers 17

    .line 1
    move-object/from16 v1, p0

    .line 2
    .line 3
    invoke-virtual {v1}, Ls;->u()Z

    .line 4
    .line 5
    .line 6
    move-result v0

    .line 7
    if-eqz v0, :cond_0

    .line 8
    .line 9
    return-void

    .line 10
    :cond_0
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 11
    .line 12
    sget-wide v8, Ls;->j:J

    .line 13
    .line 14
    invoke-virtual {v0, v1, v8, v9}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 15
    .line 16
    .line 17
    move-result-object v0

    .line 18
    check-cast v0, Lf0;

    .line 19
    .line 20
    move-object v10, v0

    .line 21
    :cond_1
    :goto_0
    sget-object v0, Ls;->e:Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;

    .line 22
    .line 23
    invoke-virtual {v0, v1}, Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;->getAndIncrement(Ljava/lang/Object;)J

    .line 24
    .line 25
    .line 26
    move-result-wide v11

    .line 27
    sget v0, Lu;->b:I

    .line 28
    .line 29
    int-to-long v2, v0

    .line 30
    div-long v6, v11, v2

    .line 31
    .line 32
    invoke-virtual {v1}, Ls;->m()J

    .line 33
    .line 34
    .line 35
    move-result-wide v2

    .line 36
    cmp-long v0, v2, v11

    .line 37
    .line 38
    if-gtz v0, :cond_3

    .line 39
    .line 40
    iget-wide v2, v10, Lu7;->d:J

    .line 41
    .line 42
    cmp-long v0, v2, v6

    .line 43
    .line 44
    if-gez v0, :cond_2

    .line 45
    .line 46
    invoke-virtual {v10}, Lc1;->c()Lc1;

    .line 47
    .line 48
    .line 49
    move-result-object v0

    .line 50
    if-eqz v0, :cond_2

    .line 51
    .line 52
    invoke-virtual {v1, v6, v7, v10}, Ls;->v(JLf0;)V

    .line 53
    .line 54
    .line 55
    :cond_2
    invoke-static {v1}, Ls;->p(Ls;)V

    .line 56
    .line 57
    .line 58
    return-void

    .line 59
    :cond_3
    iget-wide v2, v10, Lu7;->d:J

    .line 60
    .line 61
    cmp-long v0, v2, v6

    .line 62
    .line 63
    if-eqz v0, :cond_c

    .line 64
    .line 65
    sget-object v0, Lt;->i:Lt;

    .line 66
    .line 67
    :cond_4
    invoke-static {v6, v7, v10}, Ly7;->e(JLf0;)Ljava/lang/Object;

    .line 68
    .line 69
    .line 70
    move-result-object v13

    .line 71
    invoke-static {v13}, Ly8;->h(Ljava/lang/Object;)Z

    .line 72
    .line 73
    .line 74
    move-result v0

    .line 75
    if-nez v0, :cond_8

    .line 76
    .line 77
    invoke-static {v13}, Ly8;->e(Ljava/lang/Object;)Lu7;

    .line 78
    .line 79
    .line 80
    move-result-object v5

    .line 81
    :cond_5
    :goto_1
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 82
    .line 83
    invoke-virtual {v0, v1, v8, v9}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 84
    .line 85
    .line 86
    move-result-object v0

    .line 87
    move-object v4, v0

    .line 88
    check-cast v4, Lu7;

    .line 89
    .line 90
    iget-wide v2, v4, Lu7;->d:J

    .line 91
    .line 92
    iget-wide v14, v5, Lu7;->d:J

    .line 93
    .line 94
    cmp-long v0, v2, v14

    .line 95
    .line 96
    if-gez v0, :cond_8

    .line 97
    .line 98
    invoke-virtual {v5}, Lu7;->j()Z

    .line 99
    .line 100
    .line 101
    move-result v0

    .line 102
    if-eqz v0, :cond_4

    .line 103
    .line 104
    :cond_6
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 105
    .line 106
    sget-wide v2, Ls;->j:J

    .line 107
    .line 108
    invoke-virtual/range {v0 .. v5}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 109
    .line 110
    .line 111
    move-result v2

    .line 112
    if-eqz v2, :cond_7

    .line 113
    .line 114
    invoke-virtual {v4}, Lu7;->f()Z

    .line 115
    .line 116
    .line 117
    move-result v0

    .line 118
    if-eqz v0, :cond_8

    .line 119
    .line 120
    invoke-virtual {v4}, Lc1;->e()V

    .line 121
    .line 122
    .line 123
    goto :goto_2

    .line 124
    :cond_7
    invoke-virtual {v0, v1, v8, v9}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 125
    .line 126
    .line 127
    move-result-object v0

    .line 128
    if-eq v0, v4, :cond_6

    .line 129
    .line 130
    invoke-virtual {v5}, Lu7;->f()Z

    .line 131
    .line 132
    .line 133
    move-result v0

    .line 134
    if-eqz v0, :cond_5

    .line 135
    .line 136
    invoke-virtual {v5}, Lc1;->e()V

    .line 137
    .line 138
    .line 139
    goto :goto_1

    .line 140
    :cond_8
    :goto_2
    invoke-static {v13}, Ly8;->h(Ljava/lang/Object;)Z

    .line 141
    .line 142
    .line 143
    move-result v0

    .line 144
    const/4 v14, 0x0

    .line 145
    if-eqz v0, :cond_9

    .line 146
    .line 147
    invoke-virtual {v1}, Ls;->s()V

    .line 148
    .line 149
    .line 150
    invoke-virtual {v1, v6, v7, v10}, Ls;->v(JLf0;)V

    .line 151
    .line 152
    .line 153
    invoke-static {v1}, Ls;->p(Ls;)V

    .line 154
    .line 155
    .line 156
    goto :goto_3

    .line 157
    :cond_9
    invoke-static {v13}, Ly8;->e(Ljava/lang/Object;)Lu7;

    .line 158
    .line 159
    .line 160
    move-result-object v0

    .line 161
    check-cast v0, Lf0;

    .line 162
    .line 163
    iget-wide v2, v0, Lu7;->d:J

    .line 164
    .line 165
    cmp-long v4, v2, v6

    .line 166
    .line 167
    if-lez v4, :cond_b

    .line 168
    .line 169
    const-wide/16 v4, 0x1

    .line 170
    .line 171
    add-long/2addr v4, v11

    .line 172
    sget v0, Lu;->b:I

    .line 173
    .line 174
    int-to-long v6, v0

    .line 175
    mul-long/2addr v6, v2

    .line 176
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 177
    .line 178
    sget-wide v2, Ls;->i:J

    .line 179
    .line 180
    invoke-virtual/range {v0 .. v7}, Lsun/misc/Unsafe;->compareAndSwapLong(Ljava/lang/Object;JJJ)Z

    .line 181
    .line 182
    .line 183
    move-result v0

    .line 184
    if-eqz v0, :cond_a

    .line 185
    .line 186
    sub-long/2addr v6, v11

    .line 187
    invoke-virtual {v1, v6, v7}, Ls;->n(J)V

    .line 188
    .line 189
    .line 190
    goto :goto_3

    .line 191
    :cond_a
    invoke-static {v1}, Ls;->p(Ls;)V

    .line 192
    .line 193
    .line 194
    goto :goto_3

    .line 195
    :cond_b
    sget-boolean v2, La3;->a:Z

    .line 196
    .line 197
    move-object v14, v0

    .line 198
    :goto_3
    if-eqz v14, :cond_1

    .line 199
    .line 200
    move-object v10, v14

    .line 201
    :cond_c
    sget v0, Lu;->b:I

    .line 202
    .line 203
    int-to-long v2, v0

    .line 204
    rem-long v2, v11, v2

    .line 205
    .line 206
    long-to-int v0, v2

    .line 207
    invoke-virtual {v10, v0}, Lf0;->l(I)Ljava/lang/Object;

    .line 208
    .line 209
    .line 210
    move-result-object v2

    .line 211
    instance-of v3, v2, Ld9;

    .line 212
    .line 213
    sget-wide v4, Ls;->n:J

    .line 214
    .line 215
    if-eqz v3, :cond_e

    .line 216
    .line 217
    sget-object v3, Li;->a:Lsun/misc/Unsafe;

    .line 218
    .line 219
    invoke-virtual {v3, v1, v4, v5}, Lsun/misc/Unsafe;->getLongVolatile(Ljava/lang/Object;J)J

    .line 220
    .line 221
    .line 222
    move-result-wide v6

    .line 223
    cmp-long v3, v11, v6

    .line 224
    .line 225
    if-ltz v3, :cond_e

    .line 226
    .line 227
    sget-object v3, Lu;->g:Lp2;

    .line 228
    .line 229
    invoke-virtual {v10, v0, v2, v3}, Lf0;->k(ILjava/lang/Object;Ljava/lang/Object;)Z

    .line 230
    .line 231
    .line 232
    move-result v3

    .line 233
    if-eqz v3, :cond_e

    .line 234
    .line 235
    invoke-static {v2}, Ls;->A(Ljava/lang/Object;)Z

    .line 236
    .line 237
    .line 238
    move-result v2

    .line 239
    if-eqz v2, :cond_d

    .line 240
    .line 241
    sget-object v2, Lu;->d:Lp2;

    .line 242
    .line 243
    invoke-virtual {v10, v0, v2}, Lf0;->o(ILp2;)V

    .line 244
    .line 245
    .line 246
    goto/16 :goto_5

    .line 247
    .line 248
    :cond_d
    sget-object v2, Lu;->j:Lp2;

    .line 249
    .line 250
    invoke-virtual {v10, v0, v2}, Lf0;->o(ILp2;)V

    .line 251
    .line 252
    .line 253
    invoke-virtual {v10}, Lu7;->i()V

    .line 254
    .line 255
    .line 256
    goto :goto_4

    .line 257
    :cond_e
    invoke-virtual {v10, v0}, Lf0;->l(I)Ljava/lang/Object;

    .line 258
    .line 259
    .line 260
    move-result-object v2

    .line 261
    instance-of v3, v2, Ld9;

    .line 262
    .line 263
    if-eqz v3, :cond_11

    .line 264
    .line 265
    sget-object v3, Li;->a:Lsun/misc/Unsafe;

    .line 266
    .line 267
    invoke-virtual {v3, v1, v4, v5}, Lsun/misc/Unsafe;->getLongVolatile(Ljava/lang/Object;J)J

    .line 268
    .line 269
    .line 270
    move-result-wide v6

    .line 271
    cmp-long v3, v11, v6

    .line 272
    .line 273
    if-gez v3, :cond_f

    .line 274
    .line 275
    new-instance v3, Le9;

    .line 276
    .line 277
    move-object v6, v2

    .line 278
    check-cast v6, Ld9;

    .line 279
    .line 280
    invoke-direct {v3, v6}, Le9;-><init>(Ld9;)V

    .line 281
    .line 282
    .line 283
    invoke-virtual {v10, v0, v2, v3}, Lf0;->k(ILjava/lang/Object;Ljava/lang/Object;)Z

    .line 284
    .line 285
    .line 286
    move-result v2

    .line 287
    if-eqz v2, :cond_e

    .line 288
    .line 289
    goto :goto_5

    .line 290
    :cond_f
    sget-object v3, Lu;->g:Lp2;

    .line 291
    .line 292
    invoke-virtual {v10, v0, v2, v3}, Lf0;->k(ILjava/lang/Object;Ljava/lang/Object;)Z

    .line 293
    .line 294
    .line 295
    move-result v3

    .line 296
    if-eqz v3, :cond_e

    .line 297
    .line 298
    invoke-static {v2}, Ls;->A(Ljava/lang/Object;)Z

    .line 299
    .line 300
    .line 301
    move-result v2

    .line 302
    if-eqz v2, :cond_10

    .line 303
    .line 304
    sget-object v2, Lu;->d:Lp2;

    .line 305
    .line 306
    invoke-virtual {v10, v0, v2}, Lf0;->o(ILp2;)V

    .line 307
    .line 308
    .line 309
    goto :goto_5

    .line 310
    :cond_10
    sget-object v2, Lu;->j:Lp2;

    .line 311
    .line 312
    invoke-virtual {v10, v0, v2}, Lf0;->o(ILp2;)V

    .line 313
    .line 314
    .line 315
    invoke-virtual {v10}, Lu7;->i()V

    .line 316
    .line 317
    .line 318
    goto :goto_4

    .line 319
    :cond_11
    sget-object v3, Lu;->j:Lp2;

    .line 320
    .line 321
    if-ne v2, v3, :cond_12

    .line 322
    .line 323
    :goto_4
    invoke-static {v1}, Ls;->p(Ls;)V

    .line 324
    .line 325
    .line 326
    goto/16 :goto_0

    .line 327
    .line 328
    :cond_12
    if-nez v2, :cond_13

    .line 329
    .line 330
    sget-object v3, Lu;->e:Lp2;

    .line 331
    .line 332
    invoke-virtual {v10, v0, v2, v3}, Lf0;->k(ILjava/lang/Object;Ljava/lang/Object;)Z

    .line 333
    .line 334
    .line 335
    move-result v2

    .line 336
    if-eqz v2, :cond_e

    .line 337
    .line 338
    goto :goto_5

    .line 339
    :cond_13
    sget-object v3, Lu;->d:Lp2;

    .line 340
    .line 341
    if-eq v2, v3, :cond_14

    .line 342
    .line 343
    sget-object v3, Lu;->h:Lp2;

    .line 344
    .line 345
    if-eq v2, v3, :cond_14

    .line 346
    .line 347
    sget-object v3, Lu;->i:Lp2;

    .line 348
    .line 349
    if-eq v2, v3, :cond_14

    .line 350
    .line 351
    sget-object v3, Lu;->k:Lp2;

    .line 352
    .line 353
    if-eq v2, v3, :cond_14

    .line 354
    .line 355
    sget-object v3, Lu;->l:Lp2;

    .line 356
    .line 357
    if-eq v2, v3, :cond_14

    .line 358
    .line 359
    sget-object v3, Lu;->f:Lp2;

    .line 360
    .line 361
    if-eq v2, v3, :cond_e

    .line 362
    .line 363
    const-string v0, "Unexpected cell state: "

    .line 364
    .line 365
    invoke-static {v0, v2}, Lq;->d(Ljava/lang/String;Ljava/lang/Object;)V

    .line 366
    .line 367
    .line 368
    return-void

    .line 369
    :cond_14
    :goto_5
    invoke-static {v1}, Ls;->p(Ls;)V

    .line 370
    .line 371
    .line 372
    return-void
.end method

.method public final e(JLf0;)Lf0;
    .registers 17

    .line 1
    sget-object v0, Lu;->a:Lf0;

    .line 2
    .line 3
    sget-object v0, Lt;->i:Lt;

    .line 4
    .line 5
    :cond_0
    invoke-static/range {p1 .. p3}, Ly7;->e(JLf0;)Ljava/lang/Object;

    .line 6
    .line 7
    .line 8
    move-result-object v6

    .line 9
    invoke-static {v6}, Ly8;->h(Ljava/lang/Object;)Z

    .line 10
    .line 11
    .line 12
    move-result v0

    .line 13
    if-nez v0, :cond_4

    .line 14
    .line 15
    invoke-static {v6}, Ly8;->e(Ljava/lang/Object;)Lu7;

    .line 16
    .line 17
    .line 18
    move-result-object v5

    .line 19
    :cond_1
    :goto_0
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 20
    .line 21
    sget-wide v7, Ls;->m:J

    .line 22
    .line 23
    invoke-virtual {v0, p0, v7, v8}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 24
    .line 25
    .line 26
    move-result-object v0

    .line 27
    move-object v4, v0

    .line 28
    check-cast v4, Lu7;

    .line 29
    .line 30
    iget-wide v2, v4, Lu7;->d:J

    .line 31
    .line 32
    iget-wide v9, v5, Lu7;->d:J

    .line 33
    .line 34
    cmp-long v0, v2, v9

    .line 35
    .line 36
    if-gez v0, :cond_4

    .line 37
    .line 38
    invoke-virtual {v5}, Lu7;->j()Z

    .line 39
    .line 40
    .line 41
    move-result v0

    .line 42
    if-eqz v0, :cond_0

    .line 43
    .line 44
    :cond_2
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 45
    .line 46
    sget-wide v2, Ls;->m:J

    .line 47
    .line 48
    move-object v1, p0

    .line 49
    invoke-virtual/range {v0 .. v5}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 50
    .line 51
    .line 52
    move-result v2

    .line 53
    if-eqz v2, :cond_3

    .line 54
    .line 55
    invoke-virtual {v4}, Lu7;->f()Z

    .line 56
    .line 57
    .line 58
    move-result v0

    .line 59
    if-eqz v0, :cond_4

    .line 60
    .line 61
    invoke-virtual {v4}, Lc1;->e()V

    .line 62
    .line 63
    .line 64
    goto :goto_1

    .line 65
    :cond_3
    invoke-virtual {v0, p0, v7, v8}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 66
    .line 67
    .line 68
    move-result-object v0

    .line 69
    if-eq v0, v4, :cond_2

    .line 70
    .line 71
    invoke-virtual {v5}, Lu7;->f()Z

    .line 72
    .line 73
    .line 74
    move-result v0

    .line 75
    if-eqz v0, :cond_1

    .line 76
    .line 77
    invoke-virtual {v5}, Lc1;->e()V

    .line 78
    .line 79
    .line 80
    goto :goto_0

    .line 81
    :cond_4
    :goto_1
    invoke-static {v6}, Ly8;->h(Ljava/lang/Object;)Z

    .line 82
    .line 83
    .line 84
    move-result v0

    .line 85
    const/4 v8, 0x0

    .line 86
    if-eqz v0, :cond_5

    .line 87
    .line 88
    invoke-virtual {p0}, Ls;->s()V

    .line 89
    .line 90
    .line 91
    move-object/from16 v0, p3

    .line 92
    .line 93
    iget-wide v2, v0, Lu7;->d:J

    .line 94
    .line 95
    sget v4, Lu;->b:I

    .line 96
    .line 97
    int-to-long v4, v4

    .line 98
    mul-long/2addr v2, v4

    .line 99
    invoke-virtual {p0}, Ls;->m()J

    .line 100
    .line 101
    .line 102
    move-result-wide v4

    .line 103
    cmp-long v1, v2, v4

    .line 104
    .line 105
    if-gez v1, :cond_d

    .line 106
    .line 107
    invoke-virtual {v0}, Lc1;->b()V

    .line 108
    .line 109
    .line 110
    return-object v8

    .line 111
    :cond_5
    invoke-static {v6}, Ly8;->e(Ljava/lang/Object;)Lu7;

    .line 112
    .line 113
    .line 114
    move-result-object v0

    .line 115
    move-object v5, v0

    .line 116
    check-cast v5, Lf0;

    .line 117
    .line 118
    iget-wide v9, v5, Lu7;->d:J

    .line 119
    .line 120
    invoke-virtual {p0}, Ls;->u()Z

    .line 121
    .line 122
    .line 123
    move-result v0

    .line 124
    if-nez v0, :cond_9

    .line 125
    .line 126
    invoke-virtual {p0}, Ls;->g()J

    .line 127
    .line 128
    .line 129
    move-result-wide v2

    .line 130
    sget v0, Lu;->b:I

    .line 131
    .line 132
    int-to-long v6, v0

    .line 133
    div-long/2addr v2, v6

    .line 134
    cmp-long v0, p1, v2

    .line 135
    .line 136
    if-gtz v0, :cond_9

    .line 137
    .line 138
    :goto_2
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 139
    .line 140
    sget-wide v6, Ls;->j:J

    .line 141
    .line 142
    invoke-virtual {v0, p0, v6, v7}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 143
    .line 144
    .line 145
    move-result-object v0

    .line 146
    move-object v4, v0

    .line 147
    check-cast v4, Lu7;

    .line 148
    .line 149
    iget-wide v2, v4, Lu7;->d:J

    .line 150
    .line 151
    cmp-long v0, v2, v9

    .line 152
    .line 153
    if-gez v0, :cond_9

    .line 154
    .line 155
    invoke-virtual {v5}, Lu7;->j()Z

    .line 156
    .line 157
    .line 158
    move-result v0

    .line 159
    if-eqz v0, :cond_9

    .line 160
    .line 161
    :goto_3
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 162
    .line 163
    sget-wide v2, Ls;->j:J

    .line 164
    .line 165
    move-object v1, p0

    .line 166
    invoke-virtual/range {v0 .. v5}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 167
    .line 168
    .line 169
    move-result v2

    .line 170
    move-object v11, v5

    .line 171
    if-eqz v2, :cond_6

    .line 172
    .line 173
    invoke-virtual {v4}, Lu7;->f()Z

    .line 174
    .line 175
    .line 176
    move-result v0

    .line 177
    if-eqz v0, :cond_a

    .line 178
    .line 179
    invoke-virtual {v4}, Lc1;->e()V

    .line 180
    .line 181
    .line 182
    goto :goto_4

    .line 183
    :cond_6
    invoke-virtual {v0, p0, v6, v7}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 184
    .line 185
    .line 186
    move-result-object v0

    .line 187
    if-eq v0, v4, :cond_8

    .line 188
    .line 189
    invoke-virtual {v11}, Lu7;->f()Z

    .line 190
    .line 191
    .line 192
    move-result v0

    .line 193
    if-eqz v0, :cond_7

    .line 194
    .line 195
    invoke-virtual {v11}, Lc1;->e()V

    .line 196
    .line 197
    .line 198
    :cond_7
    move-object v5, v11

    .line 199
    goto :goto_2

    .line 200
    :cond_8
    move-object v5, v11

    .line 201
    goto :goto_3

    .line 202
    :cond_9
    move-object v11, v5

    .line 203
    :cond_a
    :goto_4
    cmp-long v0, v9, p1

    .line 204
    .line 205
    if-lez v0, :cond_e

    .line 206
    .line 207
    sget v0, Lu;->b:I

    .line 208
    .line 209
    int-to-long v2, v0

    .line 210
    mul-long v6, v9, v2

    .line 211
    .line 212
    :cond_b
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 213
    .line 214
    sget-wide v2, Ls;->n:J

    .line 215
    .line 216
    invoke-virtual {v0, p0, v2, v3}, Lsun/misc/Unsafe;->getLongVolatile(Ljava/lang/Object;J)J

    .line 217
    .line 218
    .line 219
    move-result-wide v4

    .line 220
    cmp-long v12, v4, v6

    .line 221
    .line 222
    if-gez v12, :cond_c

    .line 223
    .line 224
    move-object v1, p0

    .line 225
    invoke-virtual/range {v0 .. v7}, Lsun/misc/Unsafe;->compareAndSwapLong(Ljava/lang/Object;JJJ)Z

    .line 226
    .line 227
    .line 228
    move-result v0

    .line 229
    if-eqz v0, :cond_b

    .line 230
    .line 231
    :cond_c
    sget v0, Lu;->b:I

    .line 232
    .line 233
    int-to-long v0, v0

    .line 234
    mul-long/2addr v9, v0

    .line 235
    invoke-virtual {p0}, Ls;->m()J

    .line 236
    .line 237
    .line 238
    move-result-wide v0

    .line 239
    cmp-long v0, v9, v0

    .line 240
    .line 241
    if-gez v0, :cond_d

    .line 242
    .line 243
    invoke-virtual {v11}, Lc1;->b()V

    .line 244
    .line 245
    .line 246
    :cond_d
    return-object v8

    .line 247
    :cond_e
    sget-boolean v0, La3;->a:Z

    .line 248
    .line 249
    return-object v11
.end method

.method public final f(JLf0;)Lf0;
    .registers 20

    .line 1
    move-object/from16 v1, p0

    .line 2
    .line 3
    sget-object v0, Lu;->a:Lf0;

    .line 4
    .line 5
    sget-object v0, Lt;->i:Lt;

    .line 6
    .line 7
    :cond_0
    invoke-static/range {p1 .. p3}, Ly7;->e(JLf0;)Ljava/lang/Object;

    .line 8
    .line 9
    .line 10
    move-result-object v6

    .line 11
    invoke-static {v6}, Ly8;->h(Ljava/lang/Object;)Z

    .line 12
    .line 13
    .line 14
    move-result v0

    .line 15
    if-nez v0, :cond_4

    .line 16
    .line 17
    invoke-static {v6}, Ly8;->e(Ljava/lang/Object;)Lu7;

    .line 18
    .line 19
    .line 20
    move-result-object v5

    .line 21
    :cond_1
    :goto_0
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 22
    .line 23
    sget-wide v7, Ls;->o:J

    .line 24
    .line 25
    invoke-virtual {v0, v1, v7, v8}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 26
    .line 27
    .line 28
    move-result-object v0

    .line 29
    move-object v4, v0

    .line 30
    check-cast v4, Lu7;

    .line 31
    .line 32
    iget-wide v2, v4, Lu7;->d:J

    .line 33
    .line 34
    iget-wide v9, v5, Lu7;->d:J

    .line 35
    .line 36
    cmp-long v0, v2, v9

    .line 37
    .line 38
    if-gez v0, :cond_4

    .line 39
    .line 40
    invoke-virtual {v5}, Lu7;->j()Z

    .line 41
    .line 42
    .line 43
    move-result v0

    .line 44
    if-eqz v0, :cond_0

    .line 45
    .line 46
    :cond_2
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 47
    .line 48
    sget-wide v2, Ls;->o:J

    .line 49
    .line 50
    invoke-virtual/range {v0 .. v5}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 51
    .line 52
    .line 53
    move-result v2

    .line 54
    if-eqz v2, :cond_3

    .line 55
    .line 56
    invoke-virtual {v4}, Lu7;->f()Z

    .line 57
    .line 58
    .line 59
    move-result v0

    .line 60
    if-eqz v0, :cond_4

    .line 61
    .line 62
    invoke-virtual {v4}, Lc1;->e()V

    .line 63
    .line 64
    .line 65
    goto :goto_1

    .line 66
    :cond_3
    invoke-virtual {v0, v1, v7, v8}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 67
    .line 68
    .line 69
    move-result-object v0

    .line 70
    if-eq v0, v4, :cond_2

    .line 71
    .line 72
    invoke-virtual {v5}, Lu7;->f()Z

    .line 73
    .line 74
    .line 75
    move-result v0

    .line 76
    if-eqz v0, :cond_1

    .line 77
    .line 78
    invoke-virtual {v5}, Lc1;->e()V

    .line 79
    .line 80
    .line 81
    goto :goto_0

    .line 82
    :cond_4
    :goto_1
    invoke-static {v6}, Ly8;->h(Ljava/lang/Object;)Z

    .line 83
    .line 84
    .line 85
    move-result v0

    .line 86
    const/4 v8, 0x0

    .line 87
    if-eqz v0, :cond_6

    .line 88
    .line 89
    invoke-virtual {v1}, Ls;->s()V

    .line 90
    .line 91
    .line 92
    move-object/from16 v0, p3

    .line 93
    .line 94
    iget-wide v2, v0, Lu7;->d:J

    .line 95
    .line 96
    sget v4, Lu;->b:I

    .line 97
    .line 98
    int-to-long v4, v4

    .line 99
    mul-long/2addr v2, v4

    .line 100
    invoke-virtual {v1}, Ls;->k()J

    .line 101
    .line 102
    .line 103
    move-result-wide v4

    .line 104
    cmp-long v1, v2, v4

    .line 105
    .line 106
    if-gez v1, :cond_5

    .line 107
    .line 108
    invoke-virtual {v0}, Lc1;->b()V

    .line 109
    .line 110
    .line 111
    return-object v8

    .line 112
    :cond_5
    move-object v15, v8

    .line 113
    goto :goto_4

    .line 114
    :cond_6
    invoke-static {v6}, Ly8;->e(Ljava/lang/Object;)Lu7;

    .line 115
    .line 116
    .line 117
    move-result-object v0

    .line 118
    move-object v9, v0

    .line 119
    check-cast v9, Lf0;

    .line 120
    .line 121
    iget-wide v10, v9, Lu7;->d:J

    .line 122
    .line 123
    cmp-long v0, v10, p1

    .line 124
    .line 125
    if-lez v0, :cond_a

    .line 126
    .line 127
    sget v0, Lu;->b:I

    .line 128
    .line 129
    int-to-long v2, v0

    .line 130
    mul-long v12, v10, v2

    .line 131
    .line 132
    :goto_2
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 133
    .line 134
    sget-wide v2, Ls;->p:J

    .line 135
    .line 136
    invoke-virtual {v0, v1, v2, v3}, Lsun/misc/Unsafe;->getLongVolatile(Ljava/lang/Object;J)J

    .line 137
    .line 138
    .line 139
    move-result-wide v4

    .line 140
    const-wide v6, 0xfffffffffffffffL

    .line 141
    .line 142
    .line 143
    .line 144
    .line 145
    and-long/2addr v6, v4

    .line 146
    cmp-long v14, v6, v12

    .line 147
    .line 148
    if-ltz v14, :cond_7

    .line 149
    .line 150
    move-object v15, v8

    .line 151
    move-object/from16 p3, v9

    .line 152
    .line 153
    goto :goto_3

    .line 154
    :cond_7
    const/16 v14, 0x3c

    .line 155
    .line 156
    move-object v15, v8

    .line 157
    move-object/from16 p3, v9

    .line 158
    .line 159
    shr-long v8, v4, v14

    .line 160
    .line 161
    long-to-int v8, v8

    .line 162
    int-to-long v8, v8

    .line 163
    shl-long/2addr v8, v14

    .line 164
    add-long/2addr v6, v8

    .line 165
    invoke-virtual/range {v0 .. v7}, Lsun/misc/Unsafe;->compareAndSwapLong(Ljava/lang/Object;JJJ)Z

    .line 166
    .line 167
    .line 168
    move-result v0

    .line 169
    if-eqz v0, :cond_9

    .line 170
    .line 171
    :goto_3
    sget v0, Lu;->b:I

    .line 172
    .line 173
    int-to-long v0, v0

    .line 174
    mul-long/2addr v10, v0

    .line 175
    invoke-virtual/range {p0 .. p0}, Ls;->k()J

    .line 176
    .line 177
    .line 178
    move-result-wide v0

    .line 179
    cmp-long v0, v10, v0

    .line 180
    .line 181
    if-gez v0, :cond_8

    .line 182
    .line 183
    invoke-virtual/range {p3 .. p3}, Lc1;->b()V

    .line 184
    .line 185
    .line 186
    :cond_8
    :goto_4
    return-object v15

    .line 187
    :cond_9
    move-object/from16 v1, p0

    .line 188
    .line 189
    move-object/from16 v9, p3

    .line 190
    .line 191
    move-object v8, v15

    .line 192
    goto :goto_2

    .line 193
    :cond_a
    move-object/from16 p3, v9

    .line 194
    .line 195
    sget-boolean v0, La3;->a:Z

    .line 196
    .line 197
    return-object p3
.end method

.method public final g()J
    .registers 4

    .line 1
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 2
    .line 3
    sget-wide v1, Ls;->i:J

    .line 4
    .line 5
    invoke-virtual {v0, p0, v1, v2}, Lsun/misc/Unsafe;->getLongVolatile(Ljava/lang/Object;J)J

    .line 6
    .line 7
    .line 8
    move-result-wide v0

    .line 9
    return-wide v0
.end method

.method public final h(Ljava/lang/Throwable;)Z
    .registers 15

    .line 1
    sget-object v4, Lu;->s:Lp2;

    .line 2
    .line 3
    :goto_0
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 4
    .line 5
    sget-wide v2, Ls;->h:J

    .line 6
    .line 7
    move-object v1, p0

    .line 8
    move-object v5, p1

    .line 9
    invoke-virtual/range {v0 .. v5}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 10
    .line 11
    .line 12
    move-result p0

    .line 13
    move-object v6, v1

    .line 14
    const/4 p1, 0x1

    .line 15
    if-eqz p0, :cond_0

    .line 16
    .line 17
    move p0, p1

    .line 18
    goto :goto_1

    .line 19
    :cond_0
    invoke-virtual {v0, v6, v2, v3}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 20
    .line 21
    .line 22
    move-result-object p0

    .line 23
    if-eq p0, v4, :cond_8

    .line 24
    .line 25
    const/4 p0, 0x0

    .line 26
    :cond_1
    :goto_1
    sget-object v5, Li;->a:Lsun/misc/Unsafe;

    .line 27
    .line 28
    sget-wide v7, Ls;->p:J

    .line 29
    .line 30
    invoke-virtual {v5, v6, v7, v8}, Lsun/misc/Unsafe;->getLongVolatile(Ljava/lang/Object;J)J

    .line 31
    .line 32
    .line 33
    move-result-wide v9

    .line 34
    const/16 v0, 0x3c

    .line 35
    .line 36
    shr-long v0, v9, v0

    .line 37
    .line 38
    long-to-int v0, v0

    .line 39
    const-wide v1, 0xfffffffffffffffL

    .line 40
    .line 41
    .line 42
    .line 43
    .line 44
    if-eqz v0, :cond_2

    .line 45
    .line 46
    if-ne v0, p1, :cond_3

    .line 47
    .line 48
    and-long/2addr v1, v9

    .line 49
    const-wide/high16 v3, 0x3000000000000000L    # 1.727233711018889E-77

    .line 50
    .line 51
    :goto_2
    add-long/2addr v3, v1

    .line 52
    move-wide v11, v3

    .line 53
    goto :goto_3

    .line 54
    :cond_2
    and-long/2addr v1, v9

    .line 55
    const-wide/high16 v3, 0x2000000000000000L

    .line 56
    .line 57
    goto :goto_2

    .line 58
    :goto_3
    invoke-virtual/range {v5 .. v12}, Lsun/misc/Unsafe;->compareAndSwapLong(Ljava/lang/Object;JJJ)Z

    .line 59
    .line 60
    .line 61
    move-result v0

    .line 62
    if-eqz v0, :cond_1

    .line 63
    .line 64
    :cond_3
    invoke-virtual {v6}, Ls;->s()V

    .line 65
    .line 66
    .line 67
    if-eqz p0, :cond_7

    .line 68
    .line 69
    :goto_4
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 70
    .line 71
    sget-wide v1, Ls;->k:J

    .line 72
    .line 73
    invoke-virtual {v0, v6, v1, v2}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 74
    .line 75
    .line 76
    move-result-object v9

    .line 77
    if-nez v9, :cond_4

    .line 78
    .line 79
    sget-object v0, Lu;->q:Lp2;

    .line 80
    .line 81
    :goto_5
    move-object v10, v0

    .line 82
    goto :goto_6

    .line 83
    :cond_4
    sget-object v0, Lu;->r:Lp2;

    .line 84
    .line 85
    goto :goto_5

    .line 86
    :cond_5
    :goto_6
    sget-object v5, Li;->a:Lsun/misc/Unsafe;

    .line 87
    .line 88
    sget-wide v7, Ls;->k:J

    .line 89
    .line 90
    invoke-virtual/range {v5 .. v10}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 91
    .line 92
    .line 93
    move-result v0

    .line 94
    if-eqz v0, :cond_6

    .line 95
    .line 96
    if-eqz v9, :cond_7

    .line 97
    .line 98
    invoke-static {p1, v9}, Ly8;->a(ILjava/lang/Object;)V

    .line 99
    .line 100
    .line 101
    check-cast v9, Lc5;

    .line 102
    .line 103
    invoke-virtual {v6}, Ls;->i()Ljava/lang/Throwable;

    .line 104
    .line 105
    .line 106
    move-result-object p1

    .line 107
    invoke-interface {v9, p1}, Lc5;->d(Ljava/lang/Object;)Ljava/lang/Object;

    .line 108
    .line 109
    .line 110
    return p0

    .line 111
    :cond_6
    invoke-virtual {v5, v6, v1, v2}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 112
    .line 113
    .line 114
    move-result-object v0

    .line 115
    if-eq v0, v9, :cond_5

    .line 116
    .line 117
    goto :goto_4

    .line 118
    :cond_7
    return p0

    .line 119
    :cond_8
    move-object p1, v5

    .line 120
    move-object p0, v6

    .line 121
    goto :goto_0
.end method

.method public final i()Ljava/lang/Throwable;
    .registers 4

    .line 1
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 2
    .line 3
    sget-wide v1, Ls;->h:J

    .line 4
    .line 5
    invoke-virtual {v0, p0, v1, v2}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 6
    .line 7
    .line 8
    move-result-object p0

    .line 9
    check-cast p0, Ljava/lang/Throwable;

    .line 10
    .line 11
    return-object p0
.end method

.method public final j()Ljava/lang/Throwable;
    .registers 2

    .line 1
    invoke-virtual {p0}, Ls;->i()Ljava/lang/Throwable;

    .line 2
    .line 3
    .line 4
    move-result-object p0

    .line 5
    if-nez p0, :cond_0

    .line 6
    .line 7
    new-instance p0, Lo0;

    .line 8
    .line 9
    const-string v0, "Channel was closed"

    .line 10
    .line 11
    invoke-direct {p0, v0}, Ljava/util/NoSuchElementException;-><init>(Ljava/lang/String;)V

    .line 12
    .line 13
    .line 14
    :cond_0
    return-object p0
.end method

.method public final k()J
    .registers 4

    .line 1
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 2
    .line 3
    sget-wide v1, Ls;->n:J

    .line 4
    .line 5
    invoke-virtual {v0, p0, v1, v2}, Lsun/misc/Unsafe;->getLongVolatile(Ljava/lang/Object;J)J

    .line 6
    .line 7
    .line 8
    move-result-wide v0

    .line 9
    return-wide v0
.end method

.method public final l()Ljava/lang/Throwable;
    .registers 2

    .line 1
    invoke-virtual {p0}, Ls;->i()Ljava/lang/Throwable;

    .line 2
    .line 3
    .line 4
    move-result-object p0

    .line 5
    if-nez p0, :cond_0

    .line 6
    .line 7
    new-instance p0, Lp0;

    .line 8
    .line 9
    const-string v0, "Channel was closed"

    .line 10
    .line 11
    invoke-direct {p0, v0}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    .line 12
    .line 13
    .line 14
    :cond_0
    return-object p0
.end method

.method public final m()J
    .registers 5

    .line 1
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 2
    .line 3
    sget-wide v1, Ls;->p:J

    .line 4
    .line 5
    invoke-virtual {v0, p0, v1, v2}, Lsun/misc/Unsafe;->getLongVolatile(Ljava/lang/Object;J)J

    .line 6
    .line 7
    .line 8
    move-result-wide v0

    .line 9
    const-wide v2, 0xfffffffffffffffL

    .line 10
    .line 11
    .line 12
    .line 13
    .line 14
    and-long/2addr v0, v2

    .line 15
    return-wide v0
.end method

.method public final n(J)V
    .registers 9

    .line 1
    sget-object v0, Ls;->f:Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;

    .line 2
    .line 3
    invoke-virtual {v0, p0, p1, p2}, Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;->addAndGet(Ljava/lang/Object;J)J

    .line 4
    .line 5
    .line 6
    move-result-wide p1

    .line 7
    const-wide/high16 v0, 0x4000000000000000L    # 2.0

    .line 8
    .line 9
    and-long/2addr p1, v0

    .line 10
    const-wide/16 v2, 0x0

    .line 11
    .line 12
    cmp-long p1, p1, v2

    .line 13
    .line 14
    if-eqz p1, :cond_0

    .line 15
    .line 16
    :goto_0
    sget-object p1, Li;->a:Lsun/misc/Unsafe;

    .line 17
    .line 18
    sget-wide v4, Ls;->l:J

    .line 19
    .line 20
    invoke-virtual {p1, p0, v4, v5}, Lsun/misc/Unsafe;->getLongVolatile(Ljava/lang/Object;J)J

    .line 21
    .line 22
    .line 23
    move-result-wide p1

    .line 24
    and-long/2addr p1, v0

    .line 25
    cmp-long p1, p1, v2

    .line 26
    .line 27
    if-eqz p1, :cond_0

    .line 28
    .line 29
    goto :goto_0

    .line 30
    :cond_0
    return-void
.end method

.method public final o(Lg2;)Ljava/lang/Object;
    .registers 19

    .line 1
    move-object/from16 v0, p0

    .line 2
    .line 3
    sget-object v1, Li;->a:Lsun/misc/Unsafe;

    .line 4
    .line 5
    sget-wide v6, Ls;->m:J

    .line 6
    .line 7
    invoke-virtual {v1, v0, v6, v7}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 8
    .line 9
    .line 10
    move-result-object v1

    .line 11
    check-cast v1, Lf0;

    .line 12
    .line 13
    :cond_0
    :goto_0
    sget-object v8, Li;->a:Lsun/misc/Unsafe;

    .line 14
    .line 15
    sget-wide v9, Ls;->p:J

    .line 16
    .line 17
    invoke-virtual {v8, v0, v9, v10}, Lsun/misc/Unsafe;->getLongVolatile(Ljava/lang/Object;J)J

    .line 18
    .line 19
    .line 20
    move-result-wide v2

    .line 21
    const/4 v11, 0x1

    .line 22
    invoke-virtual {v0, v2, v3, v11}, Ls;->r(JZ)Z

    .line 23
    .line 24
    .line 25
    move-result v2

    .line 26
    if-nez v2, :cond_10

    .line 27
    .line 28
    sget-object v12, Ls;->d:Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;

    .line 29
    .line 30
    invoke-virtual {v12, v0}, Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;->getAndIncrement(Ljava/lang/Object;)J

    .line 31
    .line 32
    .line 33
    move-result-wide v3

    .line 34
    sget v2, Lu;->b:I

    .line 35
    .line 36
    int-to-long v13, v2

    .line 37
    move-object/from16 v16, v12

    .line 38
    .line 39
    div-long v11, v3, v13

    .line 40
    .line 41
    rem-long v13, v3, v13

    .line 42
    .line 43
    long-to-int v2, v13

    .line 44
    iget-wide v13, v1, Lu7;->d:J

    .line 45
    .line 46
    cmp-long v5, v13, v11

    .line 47
    .line 48
    if-eqz v5, :cond_1

    .line 49
    .line 50
    invoke-virtual {v0, v11, v12, v1}, Ls;->e(JLf0;)Lf0;

    .line 51
    .line 52
    .line 53
    move-result-object v5

    .line 54
    if-eqz v5, :cond_0

    .line 55
    .line 56
    move-object v1, v5

    .line 57
    :cond_1
    const/4 v5, 0x0

    .line 58
    invoke-virtual/range {v0 .. v5}, Ls;->B(Lf0;IJLd9;)Ljava/lang/Object;

    .line 59
    .line 60
    .line 61
    move-result-object v5

    .line 62
    sget-object v11, Lu;->m:Lp2;

    .line 63
    .line 64
    const-string v13, "unexpected"

    .line 65
    .line 66
    if-eq v5, v11, :cond_f

    .line 67
    .line 68
    sget-object v14, Lu;->o:Lp2;

    .line 69
    .line 70
    if-ne v5, v14, :cond_3

    .line 71
    .line 72
    invoke-virtual/range {p0 .. p0}, Ls;->m()J

    .line 73
    .line 74
    .line 75
    move-result-wide v8

    .line 76
    cmp-long v0, v3, v8

    .line 77
    .line 78
    if-gez v0, :cond_2

    .line 79
    .line 80
    invoke-virtual {v1}, Lc1;->b()V

    .line 81
    .line 82
    .line 83
    :cond_2
    move-object/from16 v0, p0

    .line 84
    .line 85
    goto :goto_0

    .line 86
    :cond_3
    sget-object v0, Lu;->n:Lp2;

    .line 87
    .line 88
    if-ne v5, v0, :cond_e

    .line 89
    .line 90
    invoke-static/range {p1 .. p1}, Ly8;->g(Lf1;)Lf1;

    .line 91
    .line 92
    .line 93
    move-result-object v0

    .line 94
    invoke-static {v0}, Ly8;->d(Lf1;)Lz;

    .line 95
    .line 96
    .line 97
    move-result-object v5

    .line 98
    move-object/from16 v0, p0

    .line 99
    .line 100
    :try_start_0
    invoke-virtual/range {v0 .. v5}, Ls;->B(Lf0;IJLd9;)Ljava/lang/Object;

    .line 101
    .line 102
    .line 103
    move-result-object v15

    .line 104
    if-ne v15, v11, :cond_4

    .line 105
    .line 106
    invoke-virtual {v5, v1, v2}, Lz;->a(Lf0;I)V

    .line 107
    .line 108
    .line 109
    goto/16 :goto_3

    .line 110
    .line 111
    :cond_4
    if-ne v15, v14, :cond_d

    .line 112
    .line 113
    invoke-virtual {v0}, Ls;->m()J

    .line 114
    .line 115
    .line 116
    move-result-wide v14

    .line 117
    cmp-long v2, v3, v14

    .line 118
    .line 119
    if-gez v2, :cond_5

    .line 120
    .line 121
    invoke-virtual {v1}, Lc1;->b()V

    .line 122
    .line 123
    .line 124
    :cond_5
    invoke-virtual {v8, v0, v6, v7}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 125
    .line 126
    .line 127
    move-result-object v1

    .line 128
    check-cast v1, Lf0;

    .line 129
    .line 130
    :goto_1
    sget-object v2, Li;->a:Lsun/misc/Unsafe;

    .line 131
    .line 132
    invoke-virtual {v2, v0, v9, v10}, Lsun/misc/Unsafe;->getLongVolatile(Ljava/lang/Object;J)J

    .line 133
    .line 134
    .line 135
    move-result-wide v2

    .line 136
    const/4 v15, 0x1

    .line 137
    invoke-virtual {v0, v2, v3, v15}, Ls;->r(JZ)Z

    .line 138
    .line 139
    .line 140
    move-result v2

    .line 141
    if-eqz v2, :cond_6

    .line 142
    .line 143
    invoke-virtual {v0}, Ls;->j()Ljava/lang/Throwable;

    .line 144
    .line 145
    .line 146
    move-result-object v0

    .line 147
    new-instance v1, Ll7;

    .line 148
    .line 149
    invoke-direct {v1, v0}, Ll7;-><init>(Ljava/lang/Throwable;)V

    .line 150
    .line 151
    .line 152
    invoke-virtual {v5, v1}, Lz;->j(Ljava/lang/Object;)V

    .line 153
    .line 154
    .line 155
    goto :goto_3

    .line 156
    :cond_6
    move-object/from16 v6, v16

    .line 157
    .line 158
    invoke-virtual {v6, v0}, Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;->getAndIncrement(Ljava/lang/Object;)J

    .line 159
    .line 160
    .line 161
    move-result-wide v3

    .line 162
    sget v2, Lu;->b:I

    .line 163
    .line 164
    int-to-long v7, v2

    .line 165
    move-object v14, v13

    .line 166
    div-long v12, v3, v7

    .line 167
    .line 168
    rem-long v7, v3, v7

    .line 169
    .line 170
    long-to-int v2, v7

    .line 171
    iget-wide v7, v1, Lu7;->d:J

    .line 172
    .line 173
    cmp-long v7, v7, v12

    .line 174
    .line 175
    if-eqz v7, :cond_8

    .line 176
    .line 177
    invoke-virtual {v0, v12, v13, v1}, Ls;->e(JLf0;)Lf0;

    .line 178
    .line 179
    .line 180
    move-result-object v7

    .line 181
    if-nez v7, :cond_7

    .line 182
    .line 183
    :goto_2
    move-object/from16 v16, v6

    .line 184
    .line 185
    move-object v13, v14

    .line 186
    goto :goto_1

    .line 187
    :cond_7
    move-object v1, v7

    .line 188
    :cond_8
    invoke-virtual/range {v0 .. v5}, Ls;->B(Lf0;IJLd9;)Ljava/lang/Object;

    .line 189
    .line 190
    .line 191
    move-result-object v7

    .line 192
    sget-object v0, Lu;->m:Lp2;

    .line 193
    .line 194
    if-ne v7, v0, :cond_9

    .line 195
    .line 196
    invoke-virtual {v5, v1, v2}, Lz;->a(Lf0;I)V

    .line 197
    .line 198
    .line 199
    goto :goto_3

    .line 200
    :cond_9
    sget-object v0, Lu;->o:Lp2;

    .line 201
    .line 202
    if-ne v7, v0, :cond_b

    .line 203
    .line 204
    invoke-virtual/range {p0 .. p0}, Ls;->m()J

    .line 205
    .line 206
    .line 207
    move-result-wide v7

    .line 208
    cmp-long v0, v3, v7

    .line 209
    .line 210
    if-gez v0, :cond_a

    .line 211
    .line 212
    invoke-virtual {v1}, Lc1;->b()V

    .line 213
    .line 214
    .line 215
    :cond_a
    move-object/from16 v0, p0

    .line 216
    .line 217
    goto :goto_2

    .line 218
    :cond_b
    sget-object v0, Lu;->n:Lp2;

    .line 219
    .line 220
    if-eq v7, v0, :cond_c

    .line 221
    .line 222
    invoke-virtual {v1}, Lc1;->b()V

    .line 223
    .line 224
    .line 225
    iget v0, v5, Lm3;->c:I

    .line 226
    .line 227
    const/4 v11, 0x0

    .line 228
    invoke-virtual {v5, v7, v0, v11}, Lz;->A(Ljava/lang/Object;ILq7;)V

    .line 229
    .line 230
    .line 231
    goto :goto_3

    .line 232
    :cond_c
    new-instance v0, Ljava/lang/IllegalStateException;

    .line 233
    .line 234
    invoke-direct {v0, v14}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    .line 235
    .line 236
    .line 237
    throw v0

    .line 238
    :cond_d
    invoke-virtual {v1}, Lc1;->b()V

    .line 239
    .line 240
    .line 241
    iget v0, v5, Lm3;->c:I

    .line 242
    .line 243
    const/4 v11, 0x0

    .line 244
    invoke-virtual {v5, v15, v0, v11}, Lz;->A(Ljava/lang/Object;ILq7;)V
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 245
    .line 246
    .line 247
    :goto_3
    invoke-virtual {v5}, Lz;->s()Ljava/lang/Object;

    .line 248
    .line 249
    .line 250
    move-result-object v0

    .line 251
    return-object v0

    .line 252
    :catchall_0
    move-exception v0

    .line 253
    invoke-virtual {v5}, Lz;->z()V

    .line 254
    .line 255
    .line 256
    throw v0

    .line 257
    :cond_e
    invoke-virtual {v1}, Lc1;->b()V

    .line 258
    .line 259
    .line 260
    return-object v5

    .line 261
    :cond_f
    move-object v14, v13

    .line 262
    invoke-static {v14}, Lq;->a(Ljava/lang/String;)V

    .line 263
    .line 264
    .line 265
    const/4 v11, 0x0

    .line 266
    return-object v11

    .line 267
    :cond_10
    invoke-virtual/range {p0 .. p0}, Ls;->j()Ljava/lang/Throwable;

    .line 268
    .line 269
    .line 270
    move-result-object v0

    .line 271
    invoke-static {v0}, Lb8;->b(Ljava/lang/Throwable;)Ljava/lang/Throwable;

    .line 272
    .line 273
    .line 274
    move-result-object v0

    .line 275
    throw v0
.end method

.method public q(Ljava/lang/Object;Ln8;)Ljava/lang/Object;
    .registers 29

    .line 1
    move-object/from16 v0, p0

    .line 2
    .line 3
    sget-object v1, Li;->a:Lsun/misc/Unsafe;

    .line 4
    .line 5
    sget-wide v8, Ls;->o:J

    .line 6
    .line 7
    invoke-virtual {v1, v0, v8, v9}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 8
    .line 9
    .line 10
    move-result-object v1

    .line 11
    check-cast v1, Lf0;

    .line 12
    .line 13
    :cond_0
    :goto_0
    sget-object v10, Ls;->c:Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;

    .line 14
    .line 15
    invoke-virtual {v10, v0}, Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;->getAndIncrement(Ljava/lang/Object;)J

    .line 16
    .line 17
    .line 18
    move-result-wide v2

    .line 19
    const-wide v11, 0xfffffffffffffffL

    .line 20
    .line 21
    .line 22
    .line 23
    .line 24
    and-long v4, v2, v11

    .line 25
    .line 26
    const/4 v13, 0x0

    .line 27
    invoke-virtual {v0, v2, v3, v13}, Ls;->r(JZ)Z

    .line 28
    .line 29
    .line 30
    move-result v7

    .line 31
    sget v14, Lu;->b:I

    .line 32
    .line 33
    int-to-long v2, v14

    .line 34
    move-wide v15, v11

    .line 35
    div-long v11, v4, v2

    .line 36
    .line 37
    rem-long v2, v4, v2

    .line 38
    .line 39
    long-to-int v2, v2

    .line 40
    move/from16 v18, v14

    .line 41
    .line 42
    iget-wide v13, v1, Lu7;->d:J

    .line 43
    .line 44
    cmp-long v3, v13, v11

    .line 45
    .line 46
    sget-object v13, Lx1;->b:Lx1;

    .line 47
    .line 48
    sget-object v14, Lc9;->a:Lc9;

    .line 49
    .line 50
    if-eqz v3, :cond_2

    .line 51
    .line 52
    invoke-virtual {v0, v11, v12, v1}, Ls;->f(JLf0;)Lf0;

    .line 53
    .line 54
    .line 55
    move-result-object v3

    .line 56
    if-nez v3, :cond_1

    .line 57
    .line 58
    if-eqz v7, :cond_0

    .line 59
    .line 60
    invoke-virtual/range {p0 .. p2}, Ls;->w(Ljava/lang/Object;Ln8;)Ljava/lang/Object;

    .line 61
    .line 62
    .line 63
    move-result-object v0

    .line 64
    if-ne v0, v13, :cond_19

    .line 65
    .line 66
    return-object v0

    .line 67
    :cond_1
    move-object v1, v3

    .line 68
    :cond_2
    const/4 v6, 0x0

    .line 69
    move-object/from16 v3, p1

    .line 70
    .line 71
    invoke-virtual/range {v0 .. v7}, Ls;->C(Lf0;ILjava/lang/Object;JLjava/lang/Object;Z)I

    .line 72
    .line 73
    .line 74
    move-result v6

    .line 75
    if-eqz v6, :cond_1a

    .line 76
    .line 77
    const/4 v11, 0x1

    .line 78
    if-eq v6, v11, :cond_19

    .line 79
    .line 80
    const/4 v12, 0x2

    .line 81
    if-eq v6, v12, :cond_17

    .line 82
    .line 83
    const/4 v0, 0x5

    .line 84
    const/4 v3, 0x4

    .line 85
    const/4 v7, 0x3

    .line 86
    if-eq v6, v7, :cond_6

    .line 87
    .line 88
    if-eq v6, v3, :cond_4

    .line 89
    .line 90
    if-ne v6, v0, :cond_3

    .line 91
    .line 92
    invoke-virtual {v1}, Lc1;->b()V

    .line 93
    .line 94
    .line 95
    :cond_3
    move-object/from16 v0, p0

    .line 96
    .line 97
    goto :goto_0

    .line 98
    :cond_4
    invoke-virtual/range {p0 .. p0}, Ls;->k()J

    .line 99
    .line 100
    .line 101
    move-result-wide v2

    .line 102
    cmp-long v0, v4, v2

    .line 103
    .line 104
    if-gez v0, :cond_5

    .line 105
    .line 106
    invoke-virtual {v1}, Lc1;->b()V

    .line 107
    .line 108
    .line 109
    :cond_5
    invoke-virtual/range {p0 .. p2}, Ls;->w(Ljava/lang/Object;Ln8;)Ljava/lang/Object;

    .line 110
    .line 111
    .line 112
    move-result-object v0

    .line 113
    if-ne v0, v13, :cond_19

    .line 114
    .line 115
    return-object v0

    .line 116
    :cond_6
    invoke-static/range {p2 .. p2}, Ly8;->g(Lf1;)Lf1;

    .line 117
    .line 118
    .line 119
    move-result-object v6

    .line 120
    invoke-static {v6}, Ly8;->d(Lf1;)Lz;

    .line 121
    .line 122
    .line 123
    move-result-object v6

    .line 124
    const/4 v7, 0x0

    .line 125
    move-object/from16 v0, p0

    .line 126
    .line 127
    move-wide/from16 v20, v15

    .line 128
    .line 129
    move v15, v3

    .line 130
    move-object/from16 v3, p1

    .line 131
    .line 132
    :try_start_0
    invoke-virtual/range {v0 .. v7}, Ls;->C(Lf0;ILjava/lang/Object;JLjava/lang/Object;Z)I

    .line 133
    .line 134
    .line 135
    move-result v7
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 136
    if-eqz v7, :cond_14

    .line 137
    .line 138
    if-eq v7, v11, :cond_13

    .line 139
    .line 140
    if-eq v7, v12, :cond_12

    .line 141
    .line 142
    if-eq v7, v15, :cond_10

    .line 143
    .line 144
    const-string v2, "unexpected"

    .line 145
    .line 146
    const/4 v4, 0x5

    .line 147
    if-ne v7, v4, :cond_f

    .line 148
    .line 149
    :try_start_1
    invoke-virtual {v1}, Lc1;->b()V

    .line 150
    .line 151
    .line 152
    sget-object v1, Li;->a:Lsun/misc/Unsafe;

    .line 153
    .line 154
    invoke-virtual {v1, v0, v8, v9}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 155
    .line 156
    .line 157
    move-result-object v1

    .line 158
    check-cast v1, Lf0;

    .line 159
    .line 160
    :goto_1
    invoke-virtual {v10, v0}, Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;->getAndIncrement(Ljava/lang/Object;)J

    .line 161
    .line 162
    .line 163
    move-result-wide v4

    .line 164
    and-long v7, v4, v20

    .line 165
    .line 166
    const/4 v9, 0x0

    .line 167
    invoke-virtual {v0, v4, v5, v9}, Ls;->r(JZ)Z

    .line 168
    .line 169
    .line 170
    move-result v4

    .line 171
    sget v5, Lu;->b:I

    .line 172
    .line 173
    move-object/from16 v17, v10

    .line 174
    .line 175
    int-to-long v9, v5

    .line 176
    move-object/from16 v19, v13

    .line 177
    .line 178
    div-long v12, v7, v9

    .line 179
    .line 180
    rem-long v9, v7, v9

    .line 181
    .line 182
    long-to-int v9, v9

    .line 183
    move-wide/from16 v22, v12

    .line 184
    .line 185
    iget-wide v11, v1, Lu7;->d:J

    .line 186
    .line 187
    cmp-long v11, v11, v22

    .line 188
    .line 189
    if-eqz v11, :cond_8

    .line 190
    .line 191
    move-wide/from16 v11, v22

    .line 192
    .line 193
    invoke-virtual {v0, v11, v12, v1}, Ls;->f(JLf0;)Lf0;

    .line 194
    .line 195
    .line 196
    move-result-object v11

    .line 197
    if-nez v11, :cond_7

    .line 198
    .line 199
    if-nez v4, :cond_11

    .line 200
    .line 201
    :goto_2
    move-object/from16 v10, v17

    .line 202
    .line 203
    move-object/from16 v13, v19

    .line 204
    .line 205
    goto :goto_1

    .line 206
    :cond_7
    move v1, v9

    .line 207
    move-object v9, v2

    .line 208
    move v2, v1

    .line 209
    move-object v1, v11

    .line 210
    :goto_3
    move-wide/from16 v24, v7

    .line 211
    .line 212
    move v7, v4

    .line 213
    move v8, v5

    .line 214
    move-wide/from16 v4, v24

    .line 215
    .line 216
    goto :goto_4

    .line 217
    :cond_8
    move/from16 v24, v9

    .line 218
    .line 219
    move-object v9, v2

    .line 220
    move/from16 v2, v24

    .line 221
    .line 222
    goto :goto_3

    .line 223
    :goto_4
    invoke-virtual/range {v0 .. v7}, Ls;->C(Lf0;ILjava/lang/Object;JLjava/lang/Object;Z)I

    .line 224
    .line 225
    .line 226
    move-result v11

    .line 227
    if-eqz v11, :cond_e

    .line 228
    .line 229
    const/4 v10, 0x1

    .line 230
    if-eq v11, v10, :cond_15

    .line 231
    .line 232
    const/4 v12, 0x2

    .line 233
    if-eq v11, v12, :cond_c

    .line 234
    .line 235
    const/4 v13, 0x3

    .line 236
    if-eq v11, v13, :cond_b

    .line 237
    .line 238
    if-eq v11, v15, :cond_a

    .line 239
    .line 240
    const/4 v2, 0x5

    .line 241
    if-ne v11, v2, :cond_9

    .line 242
    .line 243
    invoke-virtual {v1}, Lc1;->b()V

    .line 244
    .line 245
    .line 246
    :cond_9
    move-object v2, v9

    .line 247
    goto :goto_2

    .line 248
    :cond_a
    invoke-virtual {v0}, Ls;->k()J

    .line 249
    .line 250
    .line 251
    move-result-wide v7

    .line 252
    cmp-long v2, v4, v7

    .line 253
    .line 254
    if-gez v2, :cond_11

    .line 255
    .line 256
    invoke-virtual {v1}, Lc1;->b()V

    .line 257
    .line 258
    .line 259
    goto :goto_5

    .line 260
    :cond_b
    new-instance v0, Ljava/lang/IllegalStateException;

    .line 261
    .line 262
    invoke-direct {v0, v9}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    .line 263
    .line 264
    .line 265
    throw v0

    .line 266
    :cond_c
    if-eqz v7, :cond_d

    .line 267
    .line 268
    invoke-virtual {v1}, Lu7;->i()V

    .line 269
    .line 270
    .line 271
    goto :goto_5

    .line 272
    :cond_d
    add-int v9, v2, v8

    .line 273
    .line 274
    invoke-virtual {v6, v1, v9}, Lz;->a(Lf0;I)V

    .line 275
    .line 276
    .line 277
    goto :goto_7

    .line 278
    :cond_e
    invoke-virtual {v1}, Lc1;->b()V

    .line 279
    .line 280
    .line 281
    goto :goto_6

    .line 282
    :cond_f
    move-object v9, v2

    .line 283
    new-instance v0, Ljava/lang/IllegalStateException;

    .line 284
    .line 285
    invoke-direct {v0, v9}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    .line 286
    .line 287
    .line 288
    throw v0

    .line 289
    :cond_10
    move-object/from16 v19, v13

    .line 290
    .line 291
    invoke-virtual {v0}, Ls;->k()J

    .line 292
    .line 293
    .line 294
    move-result-wide v7

    .line 295
    cmp-long v2, v4, v7

    .line 296
    .line 297
    if-gez v2, :cond_11

    .line 298
    .line 299
    invoke-virtual {v1}, Lc1;->b()V

    .line 300
    .line 301
    .line 302
    :cond_11
    :goto_5
    invoke-virtual {v0, v3, v6}, Ls;->x(Ljava/lang/Object;Lz;)V

    .line 303
    .line 304
    .line 305
    goto :goto_7

    .line 306
    :cond_12
    move-object/from16 v19, v13

    .line 307
    .line 308
    add-int v2, v2, v18

    .line 309
    .line 310
    invoke-virtual {v6, v1, v2}, Lz;->a(Lf0;I)V

    .line 311
    .line 312
    .line 313
    goto :goto_7

    .line 314
    :cond_13
    move-object/from16 v19, v13

    .line 315
    .line 316
    invoke-virtual {v6, v14}, Lz;->j(Ljava/lang/Object;)V

    .line 317
    .line 318
    .line 319
    goto :goto_7

    .line 320
    :cond_14
    move-object/from16 v19, v13

    .line 321
    .line 322
    invoke-virtual {v1}, Lc1;->b()V

    .line 323
    .line 324
    .line 325
    :cond_15
    :goto_6
    invoke-virtual {v6, v14}, Lz;->j(Ljava/lang/Object;)V
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_0

    .line 326
    .line 327
    .line 328
    :goto_7
    invoke-virtual {v6}, Lz;->s()Ljava/lang/Object;

    .line 329
    .line 330
    .line 331
    move-result-object v0

    .line 332
    move-object/from16 v2, v19

    .line 333
    .line 334
    if-eq v0, v2, :cond_16

    .line 335
    .line 336
    move-object v0, v14

    .line 337
    :cond_16
    if-ne v0, v2, :cond_19

    .line 338
    .line 339
    return-object v0

    .line 340
    :catchall_0
    move-exception v0

    .line 341
    invoke-virtual {v6}, Lz;->z()V

    .line 342
    .line 343
    .line 344
    throw v0

    .line 345
    :cond_17
    move-object/from16 v0, p0

    .line 346
    .line 347
    move-object/from16 v3, p1

    .line 348
    .line 349
    move-object v2, v13

    .line 350
    if-eqz v7, :cond_18

    .line 351
    .line 352
    invoke-virtual {v1}, Lu7;->i()V

    .line 353
    .line 354
    .line 355
    invoke-virtual/range {p0 .. p2}, Ls;->w(Ljava/lang/Object;Ln8;)Ljava/lang/Object;

    .line 356
    .line 357
    .line 358
    move-result-object v0

    .line 359
    if-ne v0, v2, :cond_19

    .line 360
    .line 361
    return-object v0

    .line 362
    :cond_18
    sget-boolean v0, La3;->a:Z

    .line 363
    .line 364
    :cond_19
    return-object v14

    .line 365
    :cond_1a
    invoke-virtual {v1}, Lc1;->b()V

    .line 366
    .line 367
    .line 368
    return-object v14
.end method

.method public final r(JZ)Z
    .registers 15

    .line 1
    const/16 v0, 0x3c

    .line 2
    .line 3
    shr-long v0, p1, v0

    .line 4
    .line 5
    long-to-int v0, v0

    .line 6
    const/4 v1, 0x0

    .line 7
    if-eqz v0, :cond_11

    .line 8
    .line 9
    const/4 v2, 0x1

    .line 10
    if-eq v0, v2, :cond_11

    .line 11
    .line 12
    const/4 v3, 0x2

    .line 13
    const-wide v4, 0xfffffffffffffffL

    .line 14
    .line 15
    .line 16
    .line 17
    .line 18
    if-eq v0, v3, :cond_a

    .line 19
    .line 20
    const/4 p3, 0x3

    .line 21
    if-ne v0, p3, :cond_9

    .line 22
    .line 23
    and-long/2addr p1, v4

    .line 24
    invoke-virtual {p0, p1, p2}, Ls;->b(J)Lf0;

    .line 25
    .line 26
    .line 27
    move-result-object p1

    .line 28
    const/4 p2, 0x0

    .line 29
    move-object p3, p2

    .line 30
    :cond_0
    sget v0, Lu;->b:I

    .line 31
    .line 32
    sub-int/2addr v0, v2

    .line 33
    :goto_0
    const/4 v3, -0x1

    .line 34
    if-ge v3, v0, :cond_6

    .line 35
    .line 36
    iget-wide v4, p1, Lu7;->d:J

    .line 37
    .line 38
    sget v6, Lu;->b:I

    .line 39
    .line 40
    int-to-long v6, v6

    .line 41
    mul-long/2addr v4, v6

    .line 42
    int-to-long v6, v0

    .line 43
    add-long/2addr v4, v6

    .line 44
    :cond_1
    invoke-virtual {p1, v0}, Lf0;->l(I)Ljava/lang/Object;

    .line 45
    .line 46
    .line 47
    move-result-object v6

    .line 48
    sget-object v7, Lu;->i:Lp2;

    .line 49
    .line 50
    if-eq v6, v7, :cond_7

    .line 51
    .line 52
    sget-object v7, Lu;->d:Lp2;

    .line 53
    .line 54
    if-ne v6, v7, :cond_2

    .line 55
    .line 56
    invoke-virtual {p0}, Ls;->k()J

    .line 57
    .line 58
    .line 59
    move-result-wide v7

    .line 60
    cmp-long v7, v4, v7

    .line 61
    .line 62
    if-ltz v7, :cond_7

    .line 63
    .line 64
    sget-object v7, Lu;->l:Lp2;

    .line 65
    .line 66
    invoke-virtual {p1, v0, v6, v7}, Lf0;->k(ILjava/lang/Object;Ljava/lang/Object;)Z

    .line 67
    .line 68
    .line 69
    move-result v6

    .line 70
    if-eqz v6, :cond_1

    .line 71
    .line 72
    invoke-virtual {p1, v0, p2}, Lf0;->n(ILjava/lang/Object;)V

    .line 73
    .line 74
    .line 75
    invoke-virtual {p1}, Lu7;->i()V

    .line 76
    .line 77
    .line 78
    goto :goto_2

    .line 79
    :cond_2
    sget-object v7, Lu;->e:Lp2;

    .line 80
    .line 81
    if-eq v6, v7, :cond_5

    .line 82
    .line 83
    if-eqz v6, :cond_5

    .line 84
    .line 85
    instance-of v7, v6, Ld9;

    .line 86
    .line 87
    if-nez v7, :cond_3

    .line 88
    .line 89
    instance-of v7, v6, Le9;

    .line 90
    .line 91
    if-nez v7, :cond_3

    .line 92
    .line 93
    sget-object v7, Lu;->g:Lp2;

    .line 94
    .line 95
    if-eq v6, v7, :cond_7

    .line 96
    .line 97
    sget-object v8, Lu;->f:Lp2;

    .line 98
    .line 99
    if-eq v6, v8, :cond_7

    .line 100
    .line 101
    if-eq v6, v7, :cond_1

    .line 102
    .line 103
    goto :goto_2

    .line 104
    :cond_3
    invoke-virtual {p0}, Ls;->k()J

    .line 105
    .line 106
    .line 107
    move-result-wide v7

    .line 108
    cmp-long v7, v4, v7

    .line 109
    .line 110
    if-ltz v7, :cond_7

    .line 111
    .line 112
    instance-of v7, v6, Le9;

    .line 113
    .line 114
    if-eqz v7, :cond_4

    .line 115
    .line 116
    move-object v7, v6

    .line 117
    check-cast v7, Le9;

    .line 118
    .line 119
    iget-object v7, v7, Le9;->a:Ld9;

    .line 120
    .line 121
    goto :goto_1

    .line 122
    :cond_4
    move-object v7, v6

    .line 123
    check-cast v7, Ld9;

    .line 124
    .line 125
    :goto_1
    sget-object v8, Lu;->l:Lp2;

    .line 126
    .line 127
    invoke-virtual {p1, v0, v6, v8}, Lf0;->k(ILjava/lang/Object;Ljava/lang/Object;)Z

    .line 128
    .line 129
    .line 130
    move-result v6

    .line 131
    if-eqz v6, :cond_1

    .line 132
    .line 133
    invoke-static {p3, v7}, Lw5;->k(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;

    .line 134
    .line 135
    .line 136
    move-result-object p3

    .line 137
    invoke-virtual {p1, v0, p2}, Lf0;->n(ILjava/lang/Object;)V

    .line 138
    .line 139
    .line 140
    invoke-virtual {p1}, Lu7;->i()V

    .line 141
    .line 142
    .line 143
    goto :goto_2

    .line 144
    :cond_5
    sget-object v7, Lu;->l:Lp2;

    .line 145
    .line 146
    invoke-virtual {p1, v0, v6, v7}, Lf0;->k(ILjava/lang/Object;Ljava/lang/Object;)Z

    .line 147
    .line 148
    .line 149
    move-result v6

    .line 150
    if-eqz v6, :cond_1

    .line 151
    .line 152
    invoke-virtual {p1}, Lu7;->i()V

    .line 153
    .line 154
    .line 155
    :goto_2
    add-int/lit8 v0, v0, -0x1

    .line 156
    .line 157
    goto :goto_0

    .line 158
    :cond_6
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 159
    .line 160
    sget-wide v4, Lc1;->b:J

    .line 161
    .line 162
    invoke-virtual {v0, p1, v4, v5}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 163
    .line 164
    .line 165
    move-result-object p1

    .line 166
    check-cast p1, Lc1;

    .line 167
    .line 168
    check-cast p1, Lf0;

    .line 169
    .line 170
    if-nez p1, :cond_0

    .line 171
    .line 172
    :cond_7
    if-eqz p3, :cond_10

    .line 173
    .line 174
    instance-of p1, p3, Ljava/util/ArrayList;

    .line 175
    .line 176
    if-nez p1, :cond_8

    .line 177
    .line 178
    check-cast p3, Ld9;

    .line 179
    .line 180
    invoke-virtual {p0, p3, v1}, Ls;->y(Ld9;Z)V

    .line 181
    .line 182
    .line 183
    goto/16 :goto_5

    .line 184
    .line 185
    :cond_8
    check-cast p3, Ljava/util/ArrayList;

    .line 186
    .line 187
    invoke-virtual {p3}, Ljava/util/ArrayList;->size()I

    .line 188
    .line 189
    .line 190
    move-result p1

    .line 191
    sub-int/2addr p1, v2

    .line 192
    :goto_3
    if-ge v3, p1, :cond_10

    .line 193
    .line 194
    invoke-virtual {p3, p1}, Ljava/util/ArrayList;->get(I)Ljava/lang/Object;

    .line 195
    .line 196
    .line 197
    move-result-object p2

    .line 198
    check-cast p2, Ld9;

    .line 199
    .line 200
    invoke-virtual {p0, p2, v1}, Ls;->y(Ld9;Z)V

    .line 201
    .line 202
    .line 203
    add-int/lit8 p1, p1, -0x1

    .line 204
    .line 205
    goto :goto_3

    .line 206
    :cond_9
    new-instance p0, Ljava/lang/StringBuilder;

    .line 207
    .line 208
    const-string p1, "unexpected close status: "

    .line 209
    .line 210
    invoke-direct {p0, p1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 211
    .line 212
    .line 213
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 214
    .line 215
    .line 216
    invoke-virtual {p0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 217
    .line 218
    .line 219
    move-result-object p0

    .line 220
    new-instance p1, Ljava/lang/IllegalStateException;

    .line 221
    .line 222
    invoke-virtual {p0}, Ljava/lang/Object;->toString()Ljava/lang/String;

    .line 223
    .line 224
    .line 225
    move-result-object p0

    .line 226
    invoke-direct {p1, p0}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    .line 227
    .line 228
    .line 229
    throw p1

    .line 230
    :cond_a
    and-long/2addr p1, v4

    .line 231
    invoke-virtual {p0, p1, p2}, Ls;->b(J)Lf0;

    .line 232
    .line 233
    .line 234
    if-eqz p3, :cond_10

    .line 235
    .line 236
    :cond_b
    :goto_4
    sget-object p1, Li;->a:Lsun/misc/Unsafe;

    .line 237
    .line 238
    sget-wide p2, Ls;->m:J

    .line 239
    .line 240
    invoke-virtual {p1, p0, p2, p3}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 241
    .line 242
    .line 243
    move-result-object v0

    .line 244
    check-cast v0, Lf0;

    .line 245
    .line 246
    invoke-virtual {p0}, Ls;->k()J

    .line 247
    .line 248
    .line 249
    move-result-wide v7

    .line 250
    invoke-virtual {p0}, Ls;->m()J

    .line 251
    .line 252
    .line 253
    move-result-wide v3

    .line 254
    cmp-long v3, v3, v7

    .line 255
    .line 256
    if-lez v3, :cond_10

    .line 257
    .line 258
    sget v3, Lu;->b:I

    .line 259
    .line 260
    int-to-long v3, v3

    .line 261
    div-long v5, v7, v3

    .line 262
    .line 263
    iget-wide v9, v0, Lu7;->d:J

    .line 264
    .line 265
    cmp-long v9, v9, v5

    .line 266
    .line 267
    if-eqz v9, :cond_c

    .line 268
    .line 269
    invoke-virtual {p0, v5, v6, v0}, Ls;->e(JLf0;)Lf0;

    .line 270
    .line 271
    .line 272
    move-result-object v0

    .line 273
    if-nez v0, :cond_c

    .line 274
    .line 275
    invoke-virtual {p1, p0, p2, p3}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 276
    .line 277
    .line 278
    move-result-object p1

    .line 279
    check-cast p1, Lf0;

    .line 280
    .line 281
    iget-wide p1, p1, Lu7;->d:J

    .line 282
    .line 283
    cmp-long p1, p1, v5

    .line 284
    .line 285
    if-gez p1, :cond_b

    .line 286
    .line 287
    goto :goto_5

    .line 288
    :cond_c
    invoke-virtual {v0}, Lc1;->b()V

    .line 289
    .line 290
    .line 291
    rem-long p1, v7, v3

    .line 292
    .line 293
    long-to-int p1, p1

    .line 294
    :cond_d
    invoke-virtual {v0, p1}, Lf0;->l(I)Ljava/lang/Object;

    .line 295
    .line 296
    .line 297
    move-result-object p2

    .line 298
    if-eqz p2, :cond_e

    .line 299
    .line 300
    sget-object p3, Lu;->e:Lp2;

    .line 301
    .line 302
    if-eq p2, p3, :cond_e

    .line 303
    .line 304
    sget-object p1, Lu;->d:Lp2;

    .line 305
    .line 306
    if-eq p2, p1, :cond_11

    .line 307
    .line 308
    sget-object p1, Lu;->j:Lp2;

    .line 309
    .line 310
    if-eq p2, p1, :cond_f

    .line 311
    .line 312
    sget-object p1, Lu;->l:Lp2;

    .line 313
    .line 314
    if-eq p2, p1, :cond_f

    .line 315
    .line 316
    sget-object p1, Lu;->i:Lp2;

    .line 317
    .line 318
    if-eq p2, p1, :cond_f

    .line 319
    .line 320
    sget-object p1, Lu;->h:Lp2;

    .line 321
    .line 322
    if-eq p2, p1, :cond_f

    .line 323
    .line 324
    sget-object p1, Lu;->g:Lp2;

    .line 325
    .line 326
    if-eq p2, p1, :cond_11

    .line 327
    .line 328
    sget-object p1, Lu;->f:Lp2;

    .line 329
    .line 330
    if-eq p2, p1, :cond_f

    .line 331
    .line 332
    invoke-virtual {p0}, Ls;->k()J

    .line 333
    .line 334
    .line 335
    move-result-wide p1

    .line 336
    cmp-long p1, v7, p1

    .line 337
    .line 338
    if-nez p1, :cond_f

    .line 339
    .line 340
    goto :goto_6

    .line 341
    :cond_e
    sget-object p3, Lu;->h:Lp2;

    .line 342
    .line 343
    invoke-virtual {v0, p1, p2, p3}, Lf0;->k(ILjava/lang/Object;Ljava/lang/Object;)Z

    .line 344
    .line 345
    .line 346
    move-result p2

    .line 347
    if-eqz p2, :cond_d

    .line 348
    .line 349
    invoke-virtual {p0}, Ls;->d()V

    .line 350
    .line 351
    .line 352
    :cond_f
    const-wide/16 p1, 0x1

    .line 353
    .line 354
    add-long v9, v7, p1

    .line 355
    .line 356
    sget-object v3, Li;->a:Lsun/misc/Unsafe;

    .line 357
    .line 358
    sget-wide v5, Ls;->n:J

    .line 359
    .line 360
    move-object v4, p0

    .line 361
    invoke-virtual/range {v3 .. v10}, Lsun/misc/Unsafe;->compareAndSwapLong(Ljava/lang/Object;JJJ)Z

    .line 362
    .line 363
    .line 364
    goto :goto_4

    .line 365
    :cond_10
    :goto_5
    return v2

    .line 366
    :cond_11
    :goto_6
    return v1
.end method

.method public final s()V
    .registers 4

    .line 1
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 2
    .line 3
    sget-wide v1, Ls;->p:J

    .line 4
    .line 5
    invoke-virtual {v0, p0, v1, v2}, Lsun/misc/Unsafe;->getLongVolatile(Ljava/lang/Object;J)J

    .line 6
    .line 7
    .line 8
    move-result-wide v0

    .line 9
    const/4 v2, 0x0

    .line 10
    invoke-virtual {p0, v0, v1, v2}, Ls;->r(JZ)Z

    .line 11
    .line 12
    .line 13
    return-void
.end method

.method public t()Z
    .registers 1

    .line 1
    const/4 p0, 0x0

    .line 2
    return p0
.end method

.method public final toString()Ljava/lang/String;
    .registers 17

    .line 1
    move-object/from16 v0, p0

    .line 2
    .line 3
    new-instance v1, Ljava/lang/StringBuilder;

    .line 4
    .line 5
    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V

    .line 6
    .line 7
    .line 8
    sget-object v2, Li;->a:Lsun/misc/Unsafe;

    .line 9
    .line 10
    sget-wide v3, Ls;->p:J

    .line 11
    .line 12
    invoke-virtual {v2, v0, v3, v4}, Lsun/misc/Unsafe;->getLongVolatile(Ljava/lang/Object;J)J

    .line 13
    .line 14
    .line 15
    move-result-wide v3

    .line 16
    const/16 v5, 0x3c

    .line 17
    .line 18
    shr-long/2addr v3, v5

    .line 19
    long-to-int v3, v3

    .line 20
    const/4 v4, 0x3

    .line 21
    const/4 v5, 0x2

    .line 22
    if-eq v3, v5, :cond_0

    .line 23
    .line 24
    if-ne v3, v4, :cond_1

    .line 25
    .line 26
    const-string v3, "cancelled,"

    .line 27
    .line 28
    invoke-virtual {v1, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 29
    .line 30
    .line 31
    goto :goto_0

    .line 32
    :cond_0
    const-string v3, "closed,"

    .line 33
    .line 34
    invoke-virtual {v1, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 35
    .line 36
    .line 37
    :cond_1
    :goto_0
    new-instance v3, Ljava/lang/StringBuilder;

    .line 38
    .line 39
    const-string v6, "capacity="

    .line 40
    .line 41
    invoke-direct {v3, v6}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 42
    .line 43
    .line 44
    iget v6, v0, Ls;->b:I

    .line 45
    .line 46
    invoke-virtual {v3, v6}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 47
    .line 48
    .line 49
    const/16 v6, 0x2c

    .line 50
    .line 51
    invoke-virtual {v3, v6}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;

    .line 52
    .line 53
    .line 54
    invoke-virtual {v3}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 55
    .line 56
    .line 57
    move-result-object v3

    .line 58
    invoke-virtual {v1, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 59
    .line 60
    .line 61
    const-string v3, "data=["

    .line 62
    .line 63
    invoke-virtual {v1, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 64
    .line 65
    .line 66
    new-array v3, v4, [Lf0;

    .line 67
    .line 68
    sget-wide v7, Ls;->m:J

    .line 69
    .line 70
    invoke-virtual {v2, v0, v7, v8}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 71
    .line 72
    .line 73
    move-result-object v4

    .line 74
    const/4 v7, 0x0

    .line 75
    aput-object v4, v3, v7

    .line 76
    .line 77
    sget-wide v8, Ls;->o:J

    .line 78
    .line 79
    invoke-virtual {v2, v0, v8, v9}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 80
    .line 81
    .line 82
    move-result-object v4

    .line 83
    const/4 v8, 0x1

    .line 84
    aput-object v4, v3, v8

    .line 85
    .line 86
    sget-wide v9, Ls;->j:J

    .line 87
    .line 88
    invoke-virtual {v2, v0, v9, v10}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 89
    .line 90
    .line 91
    move-result-object v2

    .line 92
    aput-object v2, v3, v5

    .line 93
    .line 94
    invoke-static {v3}, Ljava/util/Arrays;->asList([Ljava/lang/Object;)Ljava/util/List;

    .line 95
    .line 96
    .line 97
    move-result-object v2

    .line 98
    invoke-virtual {v2}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 99
    .line 100
    .line 101
    new-instance v3, Ljava/util/ArrayList;

    .line 102
    .line 103
    invoke-direct {v3}, Ljava/util/ArrayList;-><init>()V

    .line 104
    .line 105
    .line 106
    invoke-interface {v2}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    .line 107
    .line 108
    .line 109
    move-result-object v2

    .line 110
    :cond_2
    :goto_1
    invoke-interface {v2}, Ljava/util/Iterator;->hasNext()Z

    .line 111
    .line 112
    .line 113
    move-result v4

    .line 114
    if-eqz v4, :cond_3

    .line 115
    .line 116
    invoke-interface {v2}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    .line 117
    .line 118
    .line 119
    move-result-object v4

    .line 120
    move-object v5, v4

    .line 121
    check-cast v5, Lf0;

    .line 122
    .line 123
    sget-object v9, Lu;->a:Lf0;

    .line 124
    .line 125
    if-eq v5, v9, :cond_2

    .line 126
    .line 127
    invoke-virtual {v3, v4}, Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z

    .line 128
    .line 129
    .line 130
    goto :goto_1

    .line 131
    :cond_3
    invoke-virtual {v3}, Ljava/util/ArrayList;->iterator()Ljava/util/Iterator;

    .line 132
    .line 133
    .line 134
    move-result-object v2

    .line 135
    invoke-interface {v2}, Ljava/util/Iterator;->hasNext()Z

    .line 136
    .line 137
    .line 138
    move-result v3

    .line 139
    if-eqz v3, :cond_14

    .line 140
    .line 141
    invoke-interface {v2}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    .line 142
    .line 143
    .line 144
    move-result-object v3

    .line 145
    invoke-interface {v2}, Ljava/util/Iterator;->hasNext()Z

    .line 146
    .line 147
    .line 148
    move-result v4

    .line 149
    if-eqz v4, :cond_6

    .line 150
    .line 151
    move-object v4, v3

    .line 152
    check-cast v4, Lf0;

    .line 153
    .line 154
    iget-wide v4, v4, Lu7;->d:J

    .line 155
    .line 156
    :cond_4
    invoke-interface {v2}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    .line 157
    .line 158
    .line 159
    move-result-object v9

    .line 160
    move-object v10, v9

    .line 161
    check-cast v10, Lf0;

    .line 162
    .line 163
    iget-wide v10, v10, Lu7;->d:J

    .line 164
    .line 165
    cmp-long v12, v4, v10

    .line 166
    .line 167
    if-lez v12, :cond_5

    .line 168
    .line 169
    move-object v3, v9

    .line 170
    move-wide v4, v10

    .line 171
    :cond_5
    invoke-interface {v2}, Ljava/util/Iterator;->hasNext()Z

    .line 172
    .line 173
    .line 174
    move-result v9

    .line 175
    if-nez v9, :cond_4

    .line 176
    .line 177
    :cond_6
    check-cast v3, Lf0;

    .line 178
    .line 179
    invoke-virtual {v0}, Ls;->k()J

    .line 180
    .line 181
    .line 182
    move-result-wide v9

    .line 183
    invoke-virtual {v0}, Ls;->m()J

    .line 184
    .line 185
    .line 186
    move-result-wide v11

    .line 187
    :goto_2
    sget v0, Lu;->b:I

    .line 188
    .line 189
    move v2, v7

    .line 190
    :goto_3
    if-ge v2, v0, :cond_f

    .line 191
    .line 192
    iget-wide v4, v3, Lu7;->d:J

    .line 193
    .line 194
    sget v13, Lu;->b:I

    .line 195
    .line 196
    int-to-long v13, v13

    .line 197
    mul-long/2addr v4, v13

    .line 198
    int-to-long v13, v2

    .line 199
    add-long/2addr v4, v13

    .line 200
    cmp-long v13, v4, v11

    .line 201
    .line 202
    if-ltz v13, :cond_7

    .line 203
    .line 204
    cmp-long v14, v4, v9

    .line 205
    .line 206
    if-gez v14, :cond_10

    .line 207
    .line 208
    :cond_7
    invoke-virtual {v3, v2}, Lf0;->l(I)Ljava/lang/Object;

    .line 209
    .line 210
    .line 211
    move-result-object v14

    .line 212
    iget-object v15, v3, Lf0;->h:Ljava/util/concurrent/atomic/AtomicReferenceArray;

    .line 213
    .line 214
    shl-int/lit8 v7, v2, 0x1

    .line 215
    .line 216
    invoke-virtual {v15, v7}, Ljava/util/concurrent/atomic/AtomicReferenceArray;->get(I)Ljava/lang/Object;

    .line 217
    .line 218
    .line 219
    move-result-object v7

    .line 220
    instance-of v15, v14, Lz;

    .line 221
    .line 222
    if-eqz v15, :cond_a

    .line 223
    .line 224
    cmp-long v4, v4, v9

    .line 225
    .line 226
    if-gez v4, :cond_8

    .line 227
    .line 228
    if-ltz v13, :cond_8

    .line 229
    .line 230
    const-string v4, "receive"

    .line 231
    .line 232
    goto/16 :goto_4

    .line 233
    .line 234
    :cond_8
    if-gez v13, :cond_9

    .line 235
    .line 236
    if-ltz v4, :cond_9

    .line 237
    .line 238
    const-string v4, "send"

    .line 239
    .line 240
    goto :goto_4

    .line 241
    :cond_9
    const-string v4, "cont"

    .line 242
    .line 243
    goto :goto_4

    .line 244
    :cond_a
    instance-of v4, v14, Le9;

    .line 245
    .line 246
    if-eqz v4, :cond_b

    .line 247
    .line 248
    new-instance v4, Ljava/lang/StringBuilder;

    .line 249
    .line 250
    const-string v5, "EB("

    .line 251
    .line 252
    invoke-direct {v4, v5}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 253
    .line 254
    .line 255
    invoke-virtual {v4, v14}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 256
    .line 257
    .line 258
    const/16 v5, 0x29

    .line 259
    .line 260
    invoke-virtual {v4, v5}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;

    .line 261
    .line 262
    .line 263
    invoke-virtual {v4}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 264
    .line 265
    .line 266
    move-result-object v4

    .line 267
    goto :goto_4

    .line 268
    :cond_b
    sget-object v4, Lu;->f:Lp2;

    .line 269
    .line 270
    invoke-static {v14, v4}, Lw5;->a(Ljava/lang/Object;Ljava/lang/Object;)Z

    .line 271
    .line 272
    .line 273
    move-result v4

    .line 274
    if-nez v4, :cond_c

    .line 275
    .line 276
    sget-object v4, Lu;->g:Lp2;

    .line 277
    .line 278
    invoke-static {v14, v4}, Lw5;->a(Ljava/lang/Object;Ljava/lang/Object;)Z

    .line 279
    .line 280
    .line 281
    move-result v4

    .line 282
    if-nez v4, :cond_c

    .line 283
    .line 284
    if-eqz v14, :cond_e

    .line 285
    .line 286
    sget-object v4, Lu;->e:Lp2;

    .line 287
    .line 288
    invoke-virtual {v14, v4}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z

    .line 289
    .line 290
    .line 291
    move-result v4

    .line 292
    if-nez v4, :cond_e

    .line 293
    .line 294
    sget-object v4, Lu;->i:Lp2;

    .line 295
    .line 296
    invoke-virtual {v14, v4}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z

    .line 297
    .line 298
    .line 299
    move-result v4

    .line 300
    if-nez v4, :cond_e

    .line 301
    .line 302
    sget-object v4, Lu;->h:Lp2;

    .line 303
    .line 304
    invoke-virtual {v14, v4}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z

    .line 305
    .line 306
    .line 307
    move-result v4

    .line 308
    if-nez v4, :cond_e

    .line 309
    .line 310
    sget-object v4, Lu;->k:Lp2;

    .line 311
    .line 312
    invoke-virtual {v14, v4}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z

    .line 313
    .line 314
    .line 315
    move-result v4

    .line 316
    if-nez v4, :cond_e

    .line 317
    .line 318
    sget-object v4, Lu;->j:Lp2;

    .line 319
    .line 320
    invoke-virtual {v14, v4}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z

    .line 321
    .line 322
    .line 323
    move-result v4

    .line 324
    if-nez v4, :cond_e

    .line 325
    .line 326
    sget-object v4, Lu;->l:Lp2;

    .line 327
    .line 328
    invoke-virtual {v14, v4}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z

    .line 329
    .line 330
    .line 331
    move-result v4

    .line 332
    if-nez v4, :cond_e

    .line 333
    .line 334
    invoke-virtual {v14}, Ljava/lang/Object;->toString()Ljava/lang/String;

    .line 335
    .line 336
    .line 337
    move-result-object v4

    .line 338
    goto :goto_4

    .line 339
    :cond_c
    const-string v4, "resuming_sender"

    .line 340
    .line 341
    :goto_4
    if-eqz v7, :cond_d

    .line 342
    .line 343
    new-instance v5, Ljava/lang/StringBuilder;

    .line 344
    .line 345
    const-string v13, "("

    .line 346
    .line 347
    invoke-direct {v5, v13}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 348
    .line 349
    .line 350
    invoke-virtual {v5, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 351
    .line 352
    .line 353
    invoke-virtual {v5, v6}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;

    .line 354
    .line 355
    .line 356
    invoke-virtual {v5, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 357
    .line 358
    .line 359
    const-string v4, "),"

    .line 360
    .line 361
    invoke-virtual {v5, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 362
    .line 363
    .line 364
    invoke-virtual {v5}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 365
    .line 366
    .line 367
    move-result-object v4

    .line 368
    invoke-virtual {v1, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 369
    .line 370
    .line 371
    goto :goto_5

    .line 372
    :cond_d
    new-instance v5, Ljava/lang/StringBuilder;

    .line 373
    .line 374
    invoke-direct {v5}, Ljava/lang/StringBuilder;-><init>()V

    .line 375
    .line 376
    .line 377
    invoke-virtual {v5, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 378
    .line 379
    .line 380
    invoke-virtual {v5, v6}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;

    .line 381
    .line 382
    .line 383
    invoke-virtual {v5}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 384
    .line 385
    .line 386
    move-result-object v4

    .line 387
    invoke-virtual {v1, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 388
    .line 389
    .line 390
    :cond_e
    :goto_5
    add-int/lit8 v2, v2, 0x1

    .line 391
    .line 392
    goto/16 :goto_3

    .line 393
    .line 394
    :cond_f
    invoke-virtual {v3}, Lc1;->c()Lc1;

    .line 395
    .line 396
    .line 397
    move-result-object v0

    .line 398
    move-object v3, v0

    .line 399
    check-cast v3, Lf0;

    .line 400
    .line 401
    if-nez v3, :cond_13

    .line 402
    .line 403
    :cond_10
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->length()I

    .line 404
    .line 405
    .line 406
    move-result v0

    .line 407
    if-eqz v0, :cond_12

    .line 408
    .line 409
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->length()I

    .line 410
    .line 411
    .line 412
    move-result v0

    .line 413
    sub-int/2addr v0, v8

    .line 414
    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->charAt(I)C

    .line 415
    .line 416
    .line 417
    move-result v0

    .line 418
    if-ne v0, v6, :cond_11

    .line 419
    .line 420
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->length()I

    .line 421
    .line 422
    .line 423
    move-result v0

    .line 424
    sub-int/2addr v0, v8

    .line 425
    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->deleteCharAt(I)Ljava/lang/StringBuilder;

    .line 426
    .line 427
    .line 428
    move-result-object v0

    .line 429
    invoke-virtual {v0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 430
    .line 431
    .line 432
    :cond_11
    const-string v0, "]"

    .line 433
    .line 434
    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 435
    .line 436
    .line 437
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 438
    .line 439
    .line 440
    move-result-object v0

    .line 441
    return-object v0

    .line 442
    :cond_12
    new-instance v0, Ljava/util/NoSuchElementException;

    .line 443
    .line 444
    const-string v1, "Char sequence is empty."

    .line 445
    .line 446
    invoke-direct {v0, v1}, Ljava/util/NoSuchElementException;-><init>(Ljava/lang/String;)V

    .line 447
    .line 448
    .line 449
    throw v0

    .line 450
    :cond_13
    const/4 v7, 0x0

    .line 451
    goto/16 :goto_2

    .line 452
    .line 453
    :cond_14
    new-instance v0, Ljava/util/NoSuchElementException;

    .line 454
    .line 455
    invoke-direct {v0}, Ljava/util/NoSuchElementException;-><init>()V

    .line 456
    .line 457
    .line 458
    throw v0
.end method

.method public final u()Z
    .registers 5

    .line 1
    invoke-virtual {p0}, Ls;->g()J

    .line 2
    .line 3
    .line 4
    move-result-wide v0

    .line 5
    const-wide/16 v2, 0x0

    .line 6
    .line 7
    cmp-long p0, v0, v2

    .line 8
    .line 9
    if-eqz p0, :cond_0

    .line 10
    .line 11
    const-wide v2, 0x7fffffffffffffffL

    .line 12
    .line 13
    .line 14
    .line 15
    .line 16
    cmp-long p0, v0, v2

    .line 17
    .line 18
    if-eqz p0, :cond_0

    .line 19
    .line 20
    const/4 p0, 0x0

    .line 21
    return p0

    .line 22
    :cond_0
    const/4 p0, 0x1

    .line 23
    return p0
.end method

.method public final v(JLf0;)V
    .registers 10

    .line 1
    :goto_0
    iget-wide v0, p3, Lu7;->d:J

    .line 2
    .line 3
    cmp-long v0, v0, p1

    .line 4
    .line 5
    if-gez v0, :cond_0

    .line 6
    .line 7
    invoke-virtual {p3}, Lc1;->c()Lc1;

    .line 8
    .line 9
    .line 10
    move-result-object v0

    .line 11
    check-cast v0, Lf0;

    .line 12
    .line 13
    if-eqz v0, :cond_0

    .line 14
    .line 15
    move-object p3, v0

    .line 16
    goto :goto_0

    .line 17
    :cond_0
    :goto_1
    move-object v5, p3

    .line 18
    :goto_2
    invoke-virtual {v5}, Lu7;->d()Z

    .line 19
    .line 20
    .line 21
    move-result p1

    .line 22
    if-eqz p1, :cond_1

    .line 23
    .line 24
    invoke-virtual {v5}, Lc1;->c()Lc1;

    .line 25
    .line 26
    .line 27
    move-result-object p1

    .line 28
    check-cast p1, Lf0;

    .line 29
    .line 30
    if-eqz p1, :cond_1

    .line 31
    .line 32
    move-object v5, p1

    .line 33
    goto :goto_2

    .line 34
    :cond_1
    :goto_3
    sget-object p1, Li;->a:Lsun/misc/Unsafe;

    .line 35
    .line 36
    sget-wide p2, Ls;->j:J

    .line 37
    .line 38
    invoke-virtual {p1, p0, p2, p3}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 39
    .line 40
    .line 41
    move-result-object p1

    .line 42
    move-object v4, p1

    .line 43
    check-cast v4, Lu7;

    .line 44
    .line 45
    iget-wide v0, v4, Lu7;->d:J

    .line 46
    .line 47
    iget-wide v2, v5, Lu7;->d:J

    .line 48
    .line 49
    cmp-long p1, v0, v2

    .line 50
    .line 51
    if-gez p1, :cond_3

    .line 52
    .line 53
    invoke-virtual {v5}, Lu7;->j()Z

    .line 54
    .line 55
    .line 56
    move-result p1

    .line 57
    if-nez p1, :cond_2

    .line 58
    .line 59
    move-object p3, v5

    .line 60
    goto :goto_1

    .line 61
    :cond_2
    :goto_4
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 62
    .line 63
    sget-wide v2, Ls;->j:J

    .line 64
    .line 65
    move-object v1, p0

    .line 66
    invoke-virtual/range {v0 .. v5}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 67
    .line 68
    .line 69
    move-result p0

    .line 70
    if-eqz p0, :cond_4

    .line 71
    .line 72
    invoke-virtual {v4}, Lu7;->f()Z

    .line 73
    .line 74
    .line 75
    move-result p0

    .line 76
    if-eqz p0, :cond_3

    .line 77
    .line 78
    invoke-virtual {v4}, Lc1;->e()V

    .line 79
    .line 80
    .line 81
    :cond_3
    return-void

    .line 82
    :cond_4
    invoke-virtual {v0, v1, p2, p3}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 83
    .line 84
    .line 85
    move-result-object p0

    .line 86
    if-eq p0, v4, :cond_6

    .line 87
    .line 88
    invoke-virtual {v5}, Lu7;->f()Z

    .line 89
    .line 90
    .line 91
    move-result p0

    .line 92
    if-eqz p0, :cond_5

    .line 93
    .line 94
    invoke-virtual {v5}, Lc1;->e()V

    .line 95
    .line 96
    .line 97
    :cond_5
    move-object p0, v1

    .line 98
    goto :goto_3

    .line 99
    :cond_6
    move-object p0, v1

    .line 100
    goto :goto_4
.end method

.method public final w(Ljava/lang/Object;Ln8;)Ljava/lang/Object;
    .registers 4

    .line 1
    new-instance p1, Lz;

    .line 2
    .line 3
    invoke-static {p2}, Ly8;->g(Lf1;)Lf1;

    .line 4
    .line 5
    .line 6
    move-result-object p2

    .line 7
    const/4 v0, 0x1

    .line 8
    invoke-direct {p1, v0, p2}, Lz;-><init>(ILf1;)V

    .line 9
    .line 10
    .line 11
    invoke-virtual {p1}, Lz;->t()V

    .line 12
    .line 13
    .line 14
    invoke-virtual {p0}, Ls;->l()Ljava/lang/Throwable;

    .line 15
    .line 16
    .line 17
    move-result-object p0

    .line 18
    sget-boolean p2, La3;->b:Z

    .line 19
    .line 20
    if-eqz p2, :cond_0

    .line 21
    .line 22
    invoke-static {p0, p1}, Lb8;->a(Ljava/lang/Throwable;Ly1;)Ljava/lang/Throwable;

    .line 23
    .line 24
    .line 25
    move-result-object p0

    .line 26
    :cond_0
    new-instance p2, Ll7;

    .line 27
    .line 28
    invoke-direct {p2, p0}, Ll7;-><init>(Ljava/lang/Throwable;)V

    .line 29
    .line 30
    .line 31
    invoke-virtual {p1, p2}, Lz;->j(Ljava/lang/Object;)V

    .line 32
    .line 33
    .line 34
    invoke-virtual {p1}, Lz;->s()Ljava/lang/Object;

    .line 35
    .line 36
    .line 37
    move-result-object p0

    .line 38
    sget-object p1, Lx1;->b:Lx1;

    .line 39
    .line 40
    if-ne p0, p1, :cond_1

    .line 41
    .line 42
    return-object p0

    .line 43
    :cond_1
    sget-object p0, Lc9;->a:Lc9;

    .line 44
    .line 45
    return-object p0
.end method

.method public final x(Ljava/lang/Object;Lz;)V
    .registers 3

    .line 1
    invoke-virtual {p0}, Ls;->l()Ljava/lang/Throwable;

    .line 2
    .line 3
    .line 4
    move-result-object p0

    .line 5
    sget-boolean p1, La3;->b:Z

    .line 6
    .line 7
    if-eqz p1, :cond_0

    .line 8
    .line 9
    invoke-static {p0, p2}, Lb8;->a(Ljava/lang/Throwable;Ly1;)Ljava/lang/Throwable;

    .line 10
    .line 11
    .line 12
    move-result-object p0

    .line 13
    :cond_0
    new-instance p1, Ll7;

    .line 14
    .line 15
    invoke-direct {p1, p0}, Ll7;-><init>(Ljava/lang/Throwable;)V

    .line 16
    .line 17
    .line 18
    invoke-virtual {p2, p1}, Lz;->j(Ljava/lang/Object;)V

    .line 19
    .line 20
    .line 21
    return-void
.end method

.method public final y(Ld9;Z)V
    .registers 4

    .line 1
    instance-of v0, p1, Lz;

    .line 2
    .line 3
    if-eqz v0, :cond_1

    .line 4
    .line 5
    check-cast p1, Lf1;

    .line 6
    .line 7
    if-eqz p2, :cond_0

    .line 8
    .line 9
    invoke-virtual {p0}, Ls;->j()Ljava/lang/Throwable;

    .line 10
    .line 11
    .line 12
    move-result-object p0

    .line 13
    goto :goto_0

    .line 14
    :cond_0
    invoke-virtual {p0}, Ls;->l()Ljava/lang/Throwable;

    .line 15
    .line 16
    .line 17
    move-result-object p0

    .line 18
    :goto_0
    new-instance p2, Ll7;

    .line 19
    .line 20
    invoke-direct {p2, p0}, Ll7;-><init>(Ljava/lang/Throwable;)V

    .line 21
    .line 22
    .line 23
    invoke-interface {p1, p2}, Lf1;->j(Ljava/lang/Object;)V

    .line 24
    .line 25
    .line 26
    return-void

    .line 27
    :cond_1
    instance-of p0, p1, Lr;

    .line 28
    .line 29
    if-eqz p0, :cond_4

    .line 30
    .line 31
    check-cast p1, Lr;

    .line 32
    .line 33
    iget-object p0, p1, Lr;->c:Lz;

    .line 34
    .line 35
    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 36
    .line 37
    .line 38
    const/4 p2, 0x0

    .line 39
    iput-object p2, p1, Lr;->c:Lz;

    .line 40
    .line 41
    sget-object p2, Lu;->l:Lp2;

    .line 42
    .line 43
    iput-object p2, p1, Lr;->b:Ljava/lang/Object;

    .line 44
    .line 45
    iget-object p1, p1, Lr;->d:Ls;

    .line 46
    .line 47
    invoke-virtual {p1}, Ls;->i()Ljava/lang/Throwable;

    .line 48
    .line 49
    .line 50
    move-result-object p1

    .line 51
    if-nez p1, :cond_2

    .line 52
    .line 53
    sget-object p1, Ljava/lang/Boolean;->FALSE:Ljava/lang/Boolean;

    .line 54
    .line 55
    invoke-virtual {p0, p1}, Lz;->j(Ljava/lang/Object;)V

    .line 56
    .line 57
    .line 58
    return-void

    .line 59
    :cond_2
    sget-boolean p2, La3;->b:Z

    .line 60
    .line 61
    if-eqz p2, :cond_3

    .line 62
    .line 63
    invoke-static {p1, p0}, Lb8;->a(Ljava/lang/Throwable;Ly1;)Ljava/lang/Throwable;

    .line 64
    .line 65
    .line 66
    move-result-object p1

    .line 67
    :cond_3
    new-instance p2, Ll7;

    .line 68
    .line 69
    invoke-direct {p2, p1}, Ll7;-><init>(Ljava/lang/Throwable;)V

    .line 70
    .line 71
    .line 72
    invoke-virtual {p0, p2}, Lz;->j(Ljava/lang/Object;)V

    .line 73
    .line 74
    .line 75
    return-void

    .line 76
    :cond_4
    const-string p0, "Unexpected waiter: "

    .line 77
    .line 78
    invoke-static {p0, p1}, Lq;->d(Ljava/lang/String;Ljava/lang/Object;)V

    .line 79
    .line 80
    .line 81
    return-void
.end method

.method public final z(Ljava/lang/Object;Ljava/lang/Object;)Z
    .registers 6

    .line 1
    instance-of p0, p1, Lr;

    .line 2
    .line 3
    const/4 v0, 0x0

    .line 4
    const/4 v1, 0x1

    .line 5
    const/4 v2, 0x0

    .line 6
    if-eqz p0, :cond_1

    .line 7
    .line 8
    check-cast p1, Lr;

    .line 9
    .line 10
    iget-object p0, p1, Lr;->c:Lz;

    .line 11
    .line 12
    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 13
    .line 14
    .line 15
    iput-object v2, p1, Lr;->c:Lz;

    .line 16
    .line 17
    iput-object p2, p1, Lr;->b:Ljava/lang/Object;

    .line 18
    .line 19
    sget-object p1, Ljava/lang/Boolean;->TRUE:Ljava/lang/Boolean;

    .line 20
    .line 21
    sget-object p2, Lu;->a:Lf0;

    .line 22
    .line 23
    invoke-virtual {p0, p1, v2}, Lz;->C(Ljava/lang/Object;Lq7;)Lp2;

    .line 24
    .line 25
    .line 26
    move-result-object p1

    .line 27
    if-eqz p1, :cond_0

    .line 28
    .line 29
    sget-boolean p1, La3;->a:Z

    .line 30
    .line 31
    iget p1, p0, Lm3;->c:I

    .line 32
    .line 33
    invoke-virtual {p0, p1}, Lz;->q(I)V

    .line 34
    .line 35
    .line 36
    return v1

    .line 37
    :cond_0
    return v0

    .line 38
    :cond_1
    instance-of p0, p1, Lz;

    .line 39
    .line 40
    if-eqz p0, :cond_3

    .line 41
    .line 42
    check-cast p1, Lz;

    .line 43
    .line 44
    sget-object p0, Lu;->a:Lf0;

    .line 45
    .line 46
    invoke-virtual {p1, p2, v2}, Lz;->C(Ljava/lang/Object;Lq7;)Lp2;

    .line 47
    .line 48
    .line 49
    move-result-object p0

    .line 50
    if-eqz p0, :cond_2

    .line 51
    .line 52
    sget-boolean p0, La3;->a:Z

    .line 53
    .line 54
    iget p0, p1, Lm3;->c:I

    .line 55
    .line 56
    invoke-virtual {p1, p0}, Lz;->q(I)V

    .line 57
    .line 58
    .line 59
    return v1

    .line 60
    :cond_2
    return v0

    .line 61
    :cond_3
    const-string p0, "Unexpected receiver type: "

    .line 62
    .line 63
    invoke-static {p0, p1}, Lq;->d(Ljava/lang/String;Ljava/lang/Object;)V

    .line 64
    .line 65
    .line 66
    return v0
.end method
