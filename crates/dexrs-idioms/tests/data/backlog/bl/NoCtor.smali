.class public Lbl/NoCtor;
.super Lbl/NB;

# R8 removed every constructor of the class, which the program never instantiates. NB has no
# constructor without parameters, so javac's default constructor would not compile.

.field public static greeting:Ljava/lang/String;

.method static constructor <clinit>()V
    .registers 2
    const-string v0, "hi"
    const-string v1, "!"
    invoke-virtual {v0, v1}, Ljava/lang/String;->concat(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v0
    sput-object v0, Lbl/NoCtor;->greeting:Ljava/lang/String;
    return-void
.end method

.method public static twice(Ljava/lang/String;)Ljava/lang/String;
    .registers 2
    invoke-virtual {p0, p0}, Ljava/lang/String;->concat(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public tagged()Ljava/lang/String;
    .registers 2
    iget-object v0, p0, Lbl/NoCtor;->tag:Ljava/lang/String;
    return-object v0
.end method
