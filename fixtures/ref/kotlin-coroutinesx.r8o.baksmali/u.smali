.class public abstract Lu;
.super Ljava/lang/Object;
.source "r8-map-id-d7e70f5f5328aa3d107365cfdb4ad048c82b029c680380c58b027c143902cb4c"


# static fields
.field public static final a:Lf0;

.field public static final b:I

.field public static final c:I

.field public static final d:Lp2;

.field public static final e:Lp2;

.field public static final f:Lp2;

.field public static final g:Lp2;

.field public static final h:Lp2;

.field public static final i:Lp2;

.field public static final j:Lp2;

.field public static final k:Lp2;

.field public static final l:Lp2;

.field public static final m:Lp2;

.field public static final n:Lp2;

.field public static final o:Lp2;

.field public static final p:Lp2;

.field public static final q:Lp2;

.field public static final r:Lp2;

.field public static final s:Lp2;


# direct methods
.method static constructor <clinit>()V
    .registers 6

    .line 1
    new-instance v0, Lf0;

    .line 2
    .line 3
    const/4 v4, 0x0

    .line 4
    const/4 v5, 0x0

    .line 5
    const-wide/16 v1, -0x1

    .line 6
    .line 7
    const/4 v3, 0x0

    .line 8
    invoke-direct/range {v0 .. v5}, Lf0;-><init>(JLf0;Ls;I)V

    .line 9
    .line 10
    .line 11
    sput-object v0, Lu;->a:Lf0;

    .line 12
    .line 13
    const-string v0, "kotlinx.coroutines.bufferedChannel.segmentSize"

    .line 14
    .line 15
    const/16 v1, 0x20

    .line 16
    .line 17
    const/16 v2, 0xc

    .line 18
    .line 19
    invoke-static {v0, v1, v2}, Lw5;->n(Ljava/lang/String;II)I

    .line 20
    .line 21
    .line 22
    move-result v0

    .line 23
    sput v0, Lu;->b:I

    .line 24
    .line 25
    const-string v0, "kotlinx.coroutines.bufferedChannel.expandBufferCompletionWaitIterations"

    .line 26
    .line 27
    const/16 v1, 0x2710

    .line 28
    .line 29
    invoke-static {v0, v1, v2}, Lw5;->n(Ljava/lang/String;II)I

    .line 30
    .line 31
    .line 32
    move-result v0

    .line 33
    sput v0, Lu;->c:I

    .line 34
    .line 35
    new-instance v0, Lp2;

    .line 36
    .line 37
    const-string v1, "BUFFERED"

    .line 38
    .line 39
    const/4 v2, 0x3

    .line 40
    invoke-direct {v0, v1, v2}, Lp2;-><init>(Ljava/lang/Object;B)V

    .line 41
    .line 42
    .line 43
    sput-object v0, Lu;->d:Lp2;

    .line 44
    .line 45
    new-instance v0, Lp2;

    .line 46
    .line 47
    const-string v1, "SHOULD_BUFFER"

    .line 48
    .line 49
    invoke-direct {v0, v1, v2}, Lp2;-><init>(Ljava/lang/Object;B)V

    .line 50
    .line 51
    .line 52
    sput-object v0, Lu;->e:Lp2;

    .line 53
    .line 54
    new-instance v0, Lp2;

    .line 55
    .line 56
    const-string v1, "S_RESUMING_BY_RCV"

    .line 57
    .line 58
    invoke-direct {v0, v1, v2}, Lp2;-><init>(Ljava/lang/Object;B)V

    .line 59
    .line 60
    .line 61
    sput-object v0, Lu;->f:Lp2;

    .line 62
    .line 63
    new-instance v0, Lp2;

    .line 64
    .line 65
    const-string v1, "RESUMING_BY_EB"

    .line 66
    .line 67
    invoke-direct {v0, v1, v2}, Lp2;-><init>(Ljava/lang/Object;B)V

    .line 68
    .line 69
    .line 70
    sput-object v0, Lu;->g:Lp2;

    .line 71
    .line 72
    new-instance v0, Lp2;

    .line 73
    .line 74
    const-string v1, "POISONED"

    .line 75
    .line 76
    invoke-direct {v0, v1, v2}, Lp2;-><init>(Ljava/lang/Object;B)V

    .line 77
    .line 78
    .line 79
    sput-object v0, Lu;->h:Lp2;

    .line 80
    .line 81
    new-instance v0, Lp2;

    .line 82
    .line 83
    const-string v1, "DONE_RCV"

    .line 84
    .line 85
    invoke-direct {v0, v1, v2}, Lp2;-><init>(Ljava/lang/Object;B)V

    .line 86
    .line 87
    .line 88
    sput-object v0, Lu;->i:Lp2;

    .line 89
    .line 90
    new-instance v0, Lp2;

    .line 91
    .line 92
    const-string v1, "INTERRUPTED_SEND"

    .line 93
    .line 94
    invoke-direct {v0, v1, v2}, Lp2;-><init>(Ljava/lang/Object;B)V

    .line 95
    .line 96
    .line 97
    sput-object v0, Lu;->j:Lp2;

    .line 98
    .line 99
    new-instance v0, Lp2;

    .line 100
    .line 101
    const-string v1, "INTERRUPTED_RCV"

    .line 102
    .line 103
    invoke-direct {v0, v1, v2}, Lp2;-><init>(Ljava/lang/Object;B)V

    .line 104
    .line 105
    .line 106
    sput-object v0, Lu;->k:Lp2;

    .line 107
    .line 108
    new-instance v0, Lp2;

    .line 109
    .line 110
    const-string v1, "CHANNEL_CLOSED"

    .line 111
    .line 112
    invoke-direct {v0, v1, v2}, Lp2;-><init>(Ljava/lang/Object;B)V

    .line 113
    .line 114
    .line 115
    sput-object v0, Lu;->l:Lp2;

    .line 116
    .line 117
    new-instance v0, Lp2;

    .line 118
    .line 119
    const-string v1, "SUSPEND"

    .line 120
    .line 121
    invoke-direct {v0, v1, v2}, Lp2;-><init>(Ljava/lang/Object;B)V

    .line 122
    .line 123
    .line 124
    sput-object v0, Lu;->m:Lp2;

    .line 125
    .line 126
    new-instance v0, Lp2;

    .line 127
    .line 128
    const-string v1, "SUSPEND_NO_WAITER"

    .line 129
    .line 130
    invoke-direct {v0, v1, v2}, Lp2;-><init>(Ljava/lang/Object;B)V

    .line 131
    .line 132
    .line 133
    sput-object v0, Lu;->n:Lp2;

    .line 134
    .line 135
    new-instance v0, Lp2;

    .line 136
    .line 137
    const-string v1, "FAILED"

    .line 138
    .line 139
    invoke-direct {v0, v1, v2}, Lp2;-><init>(Ljava/lang/Object;B)V

    .line 140
    .line 141
    .line 142
    sput-object v0, Lu;->o:Lp2;

    .line 143
    .line 144
    new-instance v0, Lp2;

    .line 145
    .line 146
    const-string v1, "NO_RECEIVE_RESULT"

    .line 147
    .line 148
    invoke-direct {v0, v1, v2}, Lp2;-><init>(Ljava/lang/Object;B)V

    .line 149
    .line 150
    .line 151
    sput-object v0, Lu;->p:Lp2;

    .line 152
    .line 153
    new-instance v0, Lp2;

    .line 154
    .line 155
    const-string v1, "CLOSE_HANDLER_CLOSED"

    .line 156
    .line 157
    invoke-direct {v0, v1, v2}, Lp2;-><init>(Ljava/lang/Object;B)V

    .line 158
    .line 159
    .line 160
    sput-object v0, Lu;->q:Lp2;

    .line 161
    .line 162
    new-instance v0, Lp2;

    .line 163
    .line 164
    const-string v1, "CLOSE_HANDLER_INVOKED"

    .line 165
    .line 166
    invoke-direct {v0, v1, v2}, Lp2;-><init>(Ljava/lang/Object;B)V

    .line 167
    .line 168
    .line 169
    sput-object v0, Lu;->r:Lp2;

    .line 170
    .line 171
    new-instance v0, Lp2;

    .line 172
    .line 173
    const-string v1, "NO_CLOSE_CAUSE"

    .line 174
    .line 175
    invoke-direct {v0, v1, v2}, Lp2;-><init>(Ljava/lang/Object;B)V

    .line 176
    .line 177
    .line 178
    sput-object v0, Lu;->s:Lp2;

    .line 179
    .line 180
    return-void
.end method
