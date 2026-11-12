.class public Lbl/Log;
.super Ljava/lang/Object;

.field public static n:I

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public static make(Ljava/lang/String;)Ljava/lang/String;
    .registers 4
    sget v0, Lbl/Log;->n:I
    add-int/lit8 v1, v0, 0x1
    sput v1, Lbl/Log;->n:I
    new-instance v1, Ljava/lang/StringBuilder;
    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V
    invoke-virtual {v1, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v1
    return-object v1
.end method

.method public static note(Ljava/lang/String;)V
    .registers 3
    sget-object v0, Ljava/lang/System;->out:Ljava/io/PrintStream;
    invoke-virtual {v0, p0}, Ljava/io/PrintStream;->println(Ljava/lang/String;)V
    sget v0, Lbl/Log;->n:I
    add-int/lit8 v0, v0, 0x1
    sput v0, Lbl/Log;->n:I
    return-void
.end method

.method public static count()I
    .registers 1
    sget v0, Lbl/Log;->n:I
    return v0
.end method

# Prints Ifc.A and Ifc.B as they are when it runs.
.method public static peekIfc()V
    .registers 3
    sget-object v0, Ljava/lang/System;->out:Ljava/io/PrintStream;
    new-instance v1, Ljava/lang/StringBuilder;
    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V
    sget-object v2, Lbl/Ifc;->A:Ljava/lang/String;
    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    sget-object v2, Lbl/Ifc;->B:Ljava/util/List;
    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v1
    invoke-virtual {v0, v1}, Ljava/io/PrintStream;->println(Ljava/lang/String;)V
    return-void
.end method


# Throws NullPointerException: the originals' `throw null` constructors compute an argument of
# their super(..) call with it, so that the superclass constructor never runs, as in the DEX.
.method public static npe()Ljava/lang/Object;
    .registers 1
    const/4 v0, 0x0
    throw v0
.end method
