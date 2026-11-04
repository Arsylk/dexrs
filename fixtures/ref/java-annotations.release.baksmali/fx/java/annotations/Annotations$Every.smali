.class public interface abstract annotation Lfx/java/annotations/Annotations$Every;
.super Ljava/lang/Object;
.source "Annotations.java"

# interfaces
.implements Ljava/lang/annotation/Annotation;


# annotations
.annotation system Ldalvik/annotation/AnnotationDefault;
    value = .subannotation Lfx/java/annotations/Annotations$Every;
        b = 0x1t
        bytes = {
            -0x1t,
            0x0t,
            0x1t
        }
        c = 'c'
        d = 7.5
        f = 6.5f
        i = 0x4
        ints = {
            0x1,
            0x2,
            0x3
        }
        l = 0x5L
        level = .enum Lfx/java/annotations/Annotations$Level;->LOW:Lfx/java/annotations/Annotations$Level;
        levels = {
            .enum Lfx/java/annotations/Annotations$Level;->LOW:Lfx/java/annotations/Annotations$Level;,
            .enum Lfx/java/annotations/Annotations$Level;->HIGH:Lfx/java/annotations/Annotations$Level;
        }
        nested = .subannotation Lfx/java/annotations/Annotations$Inner;
        .end subannotation
        nesteds = {
            .subannotation Lfx/java/annotations/Annotations$Inner;
                name = "x"
            .end subannotation,
            .subannotation Lfx/java/annotations/Annotations$Inner;
                ids = {
                    0x9
                }
            .end subannotation
        }
        s = 0x2s
        str = "s"
        strs = {
            "a",
            "b"
        }
        type = Ljava/lang/Object;
        types = {
            I,
            [Ljava/lang/String;
        }
        z = true
    .end subannotation
.end annotation

.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/annotations/Annotations;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x2609
    name = "Every"
.end annotation

.annotation runtime Ljava/lang/annotation/Retention;
    value = .enum Ljava/lang/annotation/RetentionPolicy;->RUNTIME:Ljava/lang/annotation/RetentionPolicy;
.end annotation

.annotation runtime Ljava/lang/annotation/Target;
    value = {
        .enum Ljava/lang/annotation/ElementType;->TYPE:Ljava/lang/annotation/ElementType;,
        .enum Ljava/lang/annotation/ElementType;->FIELD:Ljava/lang/annotation/ElementType;,
        .enum Ljava/lang/annotation/ElementType;->METHOD:Ljava/lang/annotation/ElementType;,
        .enum Ljava/lang/annotation/ElementType;->PARAMETER:Ljava/lang/annotation/ElementType;,
        .enum Ljava/lang/annotation/ElementType;->CONSTRUCTOR:Ljava/lang/annotation/ElementType;
    }
.end annotation


# virtual methods
.method public abstract b()B
.end method

.method public abstract bytes()[B
.end method

.method public abstract c()C
.end method

.method public abstract d()D
.end method

.method public abstract f()F
.end method

.method public abstract i()I
.end method

.method public abstract ints()[I
.end method

.method public abstract l()J
.end method

.method public abstract level()Lfx/java/annotations/Annotations$Level;
.end method

.method public abstract levels()[Lfx/java/annotations/Annotations$Level;
.end method

.method public abstract nested()Lfx/java/annotations/Annotations$Inner;
.end method

.method public abstract nesteds()[Lfx/java/annotations/Annotations$Inner;
.end method

.method public abstract s()S
.end method

.method public abstract str()Ljava/lang/String;
.end method

.method public abstract strs()[Ljava/lang/String;
.end method

.method public abstract type()Ljava/lang/Class;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()",
            "Ljava/lang/Class<",
            "*>;"
        }
    .end annotation
.end method

.method public abstract types()[Ljava/lang/Class;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()[",
            "Ljava/lang/Class<",
            "*>;"
        }
    .end annotation
.end method

.method public abstract z()Z
.end method
