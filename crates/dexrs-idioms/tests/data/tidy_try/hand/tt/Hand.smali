.class public Ltt/Hand;
.super Ljava/lang/Object;
.source "Hand.java"

# The host of the hand-built bodies of tests/tidy_try.rs: its methods are re-declared with
# the bodies the tests write. It names the types and members those bodies use, so that the
# program interns them; Ltt/Missing; is named and defined nowhere (a catch type whose
# hierarchy is unknown).

.field public static missing:Ltt/Missing;

.field public static t:Ljava/lang/Throwable;

.field public static io:Ljava/io/IOException;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public static host(ILjava/lang/String;)I
    .registers 6
    invoke-static {p1}, Ljava/lang/Integer;->parseInt(Ljava/lang/String;)I
    move-result v0
    new-instance v1, Ljava/lang/RuntimeException;
    invoke-direct {v1}, Ljava/lang/RuntimeException;-><init>()V
    new-instance v1, Ljava/lang/Error;
    invoke-direct {v1}, Ljava/lang/Error;-><init>()V
    new-instance v1, Ljava/lang/Exception;
    invoke-direct {v1}, Ljava/lang/Exception;-><init>()V
    new-instance v1, Ljava/io/IOException;
    invoke-direct {v1}, Ljava/io/IOException;-><init>()V
    new-instance v1, Ljava/io/FileNotFoundException;
    invoke-direct {v1}, Ljava/io/FileNotFoundException;-><init>()V
    new-instance v1, Ljava/lang/reflect/InvocationTargetException;
    invoke-direct {v1}, Ljava/lang/reflect/InvocationTargetException;-><init>()V
    invoke-virtual {v1}, Ljava/lang/reflect/InvocationTargetException;->getTargetException()Ljava/lang/Throwable;
    move-result-object v1
    invoke-virtual {p1}, Ljava/lang/String;->length()I
    move-result v2
    invoke-static {v2}, Ljava/lang/String;->valueOf(I)Ljava/lang/String;
    move-result-object v1
    new-instance v1, Ljava/lang/StringBuilder;
    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V
    invoke-virtual {v1, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    const-class v1, Ljava/lang/Integer;
    const-class v1, Ljava/lang/Object;
    const-class v1, Ltt/Oops;
    const-class v1, Ltt/Unchecked;
    add-int/2addr v0, v2
    return v0
.end method
