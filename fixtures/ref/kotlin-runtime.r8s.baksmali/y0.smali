.class public final Ly0;
.super Ljava/lang/Object;
.source "r8-map-id-8c074b789b7d2bfb16a7197b0d1113ef9fd18f3f9cbf097ae645cffd76a73e8a"

# interfaces
.implements Lf;


# static fields
.field public static final synthetic c:J


# instance fields
.field public final a:Lf;

.field public volatile b:Ljava/lang/Object;


# direct methods
.method static constructor <clinit>()V
    .registers 3

    .line 1
    sget-object v0, Lu;->a:Lsun/misc/Unsafe;

    .line 2
    .line 3
    const-class v1, Ly0;

    .line 4
    .line 5
    const-string v2, "b"

    .line 6
    .line 7
    invoke-virtual {v1, v2}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;

    .line 8
    .line 9
    .line 10
    move-result-object v1

    .line 11
    invoke-virtual {v0, v1}, Lsun/misc/Unsafe;->objectFieldOffset(Ljava/lang/reflect/Field;)J

    .line 12
    .line 13
    .line 14
    move-result-wide v0

    .line 15
    sput-wide v0, Ly0;->c:J

    .line 16
    .line 17
    return-void
.end method

.method public constructor <init>(Lf;)V
    .registers 3

    .line 1
    sget-object v0, Lj;->b:Lj;

    .line 2
    .line 3
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 4
    .line 5
    .line 6
    iput-object p1, p0, Ly0;->a:Lf;

    .line 7
    .line 8
    iput-object v0, p0, Ly0;->b:Ljava/lang/Object;

    .line 9
    .line 10
    return-void
.end method


# virtual methods
.method public final b()Li;
    .registers 1

    .line 1
    iget-object p0, p0, Ly0;->a:Lf;

    .line 2
    .line 3
    invoke-interface {p0}, Lf;->b()Li;

    .line 4
    .line 5
    .line 6
    move-result-object p0

    .line 7
    return-object p0
.end method

.method public final d(Ljava/lang/Object;)V
    .registers 14

    .line 1
    :goto_0
    iget-object v0, p0, Ly0;->b:Ljava/lang/Object;

    .line 2
    .line 3
    sget-object v5, Lj;->b:Lj;

    .line 4
    .line 5
    if-ne v0, v5, :cond_1

    .line 6
    .line 7
    :goto_1
    sget-object v1, Lu;->a:Lsun/misc/Unsafe;

    .line 8
    .line 9
    sget-wide v3, Ly0;->c:J

    .line 10
    .line 11
    move-object v2, p0

    .line 12
    move-object v6, p1

    .line 13
    invoke-virtual/range {v1 .. v6}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 14
    .line 15
    .line 16
    move-result p0

    .line 17
    if-eqz p0, :cond_0

    .line 18
    .line 19
    return-void

    .line 20
    :cond_0
    invoke-virtual {v1, v2, v3, v4}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 21
    .line 22
    .line 23
    move-result-object p0

    .line 24
    if-ne p0, v5, :cond_4

    .line 25
    .line 26
    move-object p0, v2

    .line 27
    goto :goto_1

    .line 28
    :cond_1
    move-object v2, p0

    .line 29
    sget-object v10, Lj;->a:Lj;

    .line 30
    .line 31
    if-ne v0, v10, :cond_5

    .line 32
    .line 33
    sget-object v11, Lj;->c:Lj;

    .line 34
    .line 35
    :cond_2
    sget-object v6, Lu;->a:Lsun/misc/Unsafe;

    .line 36
    .line 37
    sget-wide v8, Ly0;->c:J

    .line 38
    .line 39
    move-object v7, v2

    .line 40
    invoke-virtual/range {v6 .. v11}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 41
    .line 42
    .line 43
    move-result p0

    .line 44
    if-eqz p0, :cond_3

    .line 45
    .line 46
    iget-object p0, v2, Ly0;->a:Lf;

    .line 47
    .line 48
    invoke-interface {p0, p1}, Lf;->d(Ljava/lang/Object;)V

    .line 49
    .line 50
    .line 51
    return-void

    .line 52
    :cond_3
    invoke-virtual {v6, v2, v8, v9}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 53
    .line 54
    .line 55
    move-result-object p0

    .line 56
    if-eq p0, v10, :cond_2

    .line 57
    .line 58
    :cond_4
    move-object p0, v2

    .line 59
    goto :goto_0

    .line 60
    :cond_5
    new-instance p0, Ljava/lang/IllegalStateException;

    .line 61
    .line 62
    const-string p1, "Already resumed"

    .line 63
    .line 64
    invoke-direct {p0, p1}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    .line 65
    .line 66
    .line 67
    throw p0
.end method

.method public final toString()Ljava/lang/String;
    .registers 3

    .line 1
    new-instance v0, Ljava/lang/StringBuilder;

    .line 2
    .line 3
    const-string v1, "SafeContinuation for "

    .line 4
    .line 5
    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 6
    .line 7
    .line 8
    iget-object p0, p0, Ly0;->a:Lf;

    .line 9
    .line 10
    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 11
    .line 12
    .line 13
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 14
    .line 15
    .line 16
    move-result-object p0

    .line 17
    return-object p0
.end method
