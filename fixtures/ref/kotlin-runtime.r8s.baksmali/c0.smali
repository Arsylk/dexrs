.class public final Lc0;
.super Ljava/lang/Object;
.source "r8-map-id-8c074b789b7d2bfb16a7197b0d1113ef9fd18f3f9cbf097ae645cffd76a73e8a"

# interfaces
.implements Ljava/util/Iterator;


# instance fields
.field public final a:Le0;

.field public b:I

.field public c:I

.field public d:I

.field public final synthetic e:B


# direct methods
.method public constructor <init>(Le0;B)V
    .registers 3

    .line 1
    iput-byte p2, p0, Lc0;->e:B

    .line 2
    .line 3
    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 4
    .line 5
    .line 6
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 7
    .line 8
    .line 9
    iput-object p1, p0, Lc0;->a:Le0;

    .line 10
    .line 11
    const/4 p2, -0x1

    .line 12
    iput p2, p0, Lc0;->c:I

    .line 13
    .line 14
    iget p1, p1, Le0;->h:I

    .line 15
    .line 16
    iput p1, p0, Lc0;->d:I

    .line 17
    .line 18
    invoke-virtual {p0}, Lc0;->b()V

    .line 19
    .line 20
    .line 21
    return-void
.end method


# virtual methods
.method public final a()V
    .registers 2

    .line 1
    iget-object v0, p0, Lc0;->a:Le0;

    .line 2
    .line 3
    iget v0, v0, Le0;->h:I

    .line 4
    .line 5
    iget p0, p0, Lc0;->d:I

    .line 6
    .line 7
    if-ne v0, p0, :cond_0

    .line 8
    .line 9
    return-void

    .line 10
    :cond_0
    new-instance p0, Ljava/util/ConcurrentModificationException;

    .line 11
    .line 12
    invoke-direct {p0}, Ljava/util/ConcurrentModificationException;-><init>()V

    .line 13
    .line 14
    .line 15
    throw p0
.end method

.method public final b()V
    .registers 4

    .line 1
    :goto_0
    iget v0, p0, Lc0;->b:I

    .line 2
    .line 3
    iget-object v1, p0, Lc0;->a:Le0;

    .line 4
    .line 5
    iget v2, v1, Le0;->f:I

    .line 6
    .line 7
    if-ge v0, v2, :cond_0

    .line 8
    .line 9
    iget-object v1, v1, Le0;->c:[I

    .line 10
    .line 11
    aget v1, v1, v0

    .line 12
    .line 13
    if-gez v1, :cond_0

    .line 14
    .line 15
    add-int/lit8 v0, v0, 0x1

    .line 16
    .line 17
    iput v0, p0, Lc0;->b:I

    .line 18
    .line 19
    goto :goto_0

    .line 20
    :cond_0
    return-void
.end method

.method public final hasNext()Z
    .registers 2

    .line 1
    iget v0, p0, Lc0;->b:I

    .line 2
    .line 3
    iget-object p0, p0, Lc0;->a:Le0;

    .line 4
    .line 5
    iget p0, p0, Le0;->f:I

    .line 6
    .line 7
    if-ge v0, p0, :cond_0

    .line 8
    .line 9
    const/4 p0, 0x1

    .line 10
    return p0

    .line 11
    :cond_0
    const/4 p0, 0x0

    .line 12
    return p0
.end method

.method public final next()Ljava/lang/Object;
    .registers 4

    .line 1
    iget-byte v0, p0, Lc0;->e:B

    .line 2
    .line 3
    iget-object v1, p0, Lc0;->a:Le0;

    .line 4
    .line 5
    packed-switch v0, :pswitch_data_0

    .line 6
    .line 7
    .line 8
    invoke-virtual {p0}, Lc0;->a()V

    .line 9
    .line 10
    .line 11
    iget v0, p0, Lc0;->b:I

    .line 12
    .line 13
    iget v2, v1, Le0;->f:I

    .line 14
    .line 15
    if-ge v0, v2, :cond_0

    .line 16
    .line 17
    add-int/lit8 v2, v0, 0x1

    .line 18
    .line 19
    iput v2, p0, Lc0;->b:I

    .line 20
    .line 21
    iput v0, p0, Lc0;->c:I

    .line 22
    .line 23
    iget-object v0, v1, Le0;->b:[Ljava/lang/Object;

    .line 24
    .line 25
    invoke-virtual {v0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 26
    .line 27
    .line 28
    iget v1, p0, Lc0;->c:I

    .line 29
    .line 30
    aget-object v0, v0, v1

    .line 31
    .line 32
    invoke-virtual {p0}, Lc0;->b()V

    .line 33
    .line 34
    .line 35
    return-object v0

    .line 36
    :cond_0
    new-instance p0, Ljava/util/NoSuchElementException;

    .line 37
    .line 38
    invoke-direct {p0}, Ljava/util/NoSuchElementException;-><init>()V

    .line 39
    .line 40
    .line 41
    throw p0

    .line 42
    :pswitch_0
    invoke-virtual {p0}, Lc0;->a()V

    .line 43
    .line 44
    .line 45
    iget v0, p0, Lc0;->b:I

    .line 46
    .line 47
    iget v2, v1, Le0;->f:I

    .line 48
    .line 49
    if-ge v0, v2, :cond_1

    .line 50
    .line 51
    add-int/lit8 v2, v0, 0x1

    .line 52
    .line 53
    iput v2, p0, Lc0;->b:I

    .line 54
    .line 55
    iput v0, p0, Lc0;->c:I

    .line 56
    .line 57
    iget-object v1, v1, Le0;->a:[Ljava/lang/Object;

    .line 58
    .line 59
    aget-object v0, v1, v0

    .line 60
    .line 61
    invoke-virtual {p0}, Lc0;->b()V

    .line 62
    .line 63
    .line 64
    return-object v0

    .line 65
    :cond_1
    new-instance p0, Ljava/util/NoSuchElementException;

    .line 66
    .line 67
    invoke-direct {p0}, Ljava/util/NoSuchElementException;-><init>()V

    .line 68
    .line 69
    .line 70
    throw p0

    .line 71
    :pswitch_1
    invoke-virtual {p0}, Lc0;->a()V

    .line 72
    .line 73
    .line 74
    iget v0, p0, Lc0;->b:I

    .line 75
    .line 76
    iget v2, v1, Le0;->f:I

    .line 77
    .line 78
    if-ge v0, v2, :cond_2

    .line 79
    .line 80
    add-int/lit8 v2, v0, 0x1

    .line 81
    .line 82
    iput v2, p0, Lc0;->b:I

    .line 83
    .line 84
    iput v0, p0, Lc0;->c:I

    .line 85
    .line 86
    new-instance v2, Ld0;

    .line 87
    .line 88
    invoke-direct {v2, v1, v0}, Ld0;-><init>(Le0;I)V

    .line 89
    .line 90
    .line 91
    invoke-virtual {p0}, Lc0;->b()V

    .line 92
    .line 93
    .line 94
    return-object v2

    .line 95
    :cond_2
    new-instance p0, Ljava/util/NoSuchElementException;

    .line 96
    .line 97
    invoke-direct {p0}, Ljava/util/NoSuchElementException;-><init>()V

    .line 98
    .line 99
    .line 100
    throw p0

    .line 101
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method

.method public final remove()V
    .registers 4

    .line 1
    invoke-virtual {p0}, Lc0;->a()V

    .line 2
    .line 3
    .line 4
    iget v0, p0, Lc0;->c:I

    .line 5
    .line 6
    const/4 v1, -0x1

    .line 7
    if-eq v0, v1, :cond_0

    .line 8
    .line 9
    iget-object v0, p0, Lc0;->a:Le0;

    .line 10
    .line 11
    invoke-virtual {v0}, Le0;->b()V

    .line 12
    .line 13
    .line 14
    iget v2, p0, Lc0;->c:I

    .line 15
    .line 16
    invoke-virtual {v0, v2}, Le0;->j(I)V

    .line 17
    .line 18
    .line 19
    iput v1, p0, Lc0;->c:I

    .line 20
    .line 21
    iget v0, v0, Le0;->h:I

    .line 22
    .line 23
    iput v0, p0, Lc0;->d:I

    .line 24
    .line 25
    return-void

    .line 26
    :cond_0
    new-instance p0, Ljava/lang/IllegalStateException;

    .line 27
    .line 28
    const-string v0, "Call next() before removing element from the iterator."

    .line 29
    .line 30
    invoke-direct {p0, v0}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    .line 31
    .line 32
    .line 33
    throw p0
.end method
